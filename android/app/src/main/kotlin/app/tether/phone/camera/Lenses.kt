package app.tether.phone.camera

import app.tether.phone.link.CameraView
import kotlinx.serialization.json.add
import kotlinx.serialization.json.addJsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.roundToInt

enum class LensKind(val wire: String) { Main("main"), Wide("wide"), Tele("tele"), Front("front"), Other("other"),
    /** All of a side together: Android goes over from one to the next while it zooms. */
    Auto("auto"),
}

data class VideoSize(val width: Int, val height: Int) {
    val pixels get() = width.toLong() * height
    override fun toString() = "${width}x$height"

    companion object {
        /** Those that are offered, smallest first. All are 16:9. */
        val STEPS = listOf(
            VideoSize(640, 360), VideoSize(960, 540), VideoSize(1280, 720),
            VideoSize(1920, 1080), VideoSize(2560, 1440), VideoSize(3840, 2160),
        )
        val FIRST = VideoSize(1280, 720)
    }
}

/** Pictures a second at which a lens can be held, and the height of the largest picture for it. */
data class Rate(val fps: Int, val most: Int)

/** One lens that Android lets this app open. */
data class Lens(
    /** Means something only to this device. */
    val id: String,
    val front: Boolean,
    val kind: LensKind,
    /** Against the main one of its side: 0.6, 1, 3. */
    val zoom: Float,
    /** What camera and encoder can do at 30 pictures a second, smallest first. Never empty. */
    val sizes: List<VideoSize>,
    /** Android's camera to open, and the one behind it that is meant; `null`: the camera itself. */
    val camera: String,
    val behind: String? = null,
    /** How the sensor sits in the device, in degrees. */
    val sensor: Int = 90,
    /** Its whole pictures, when it zooms only into the middle and Tether cuts out the part: see [wholesOf]. */
    val wholes: List<Pair<VideoSize, Double>> = emptyList(),
    /** How far it can be zoomed without another lens taking its place, as in [CameraView]. */
    val most: Int = ZOOM_UNIT,
    /** Less than all of one picture only with [LensKind.Auto]. */
    val least: Int = ZOOM_UNIT,
    /** Zoomed in, the camera itself can also send a part that is not in the middle. */
    val moves: Boolean = false,
    /** What the person can choose besides "Auto", slowest first. */
    val rates: List<Rate> = emptyList(),
) {
    fun holds(fps: Int, size: VideoSize) = rates.any { it.fps == fps && size.height <= it.most }

    /** What it can do of [view]: the PC may have meant the lens in whose place this one is. */
    fun within(view: CameraView) =
        CameraView(view.zoom.coerceIn(least, most), if (movable) view.x else 0, if (movable) view.y else 0)

    /** The camera moves the part itself, or Tether does it. */
    val movable get() = moves || wholes.isNotEmpty()

    /** The largest that is no larger than [size], or the smallest there is. */
    fun fit(size: VideoSize): VideoSize =
        sizes.lastOrNull { it.width <= size.width && it.height <= size.height } ?: sizes.first()

    fun below(size: VideoSize): VideoSize = sizes.lastOrNull { it.pixels < size.pixels } ?: size
}

data class Lenses(val all: List<Lens>) {
    private fun main(front: Boolean) = all.filter { it.front == front }.let { side ->
        side.firstOrNull { it.kind == LensKind.Main || it.kind == LensKind.Front } ?: side.firstOrNull { it.kind != LensKind.Auto }
    }

    /** The one named [id], else a main one: the PC may know one that is not there any more. */
    fun pick(id: String?): Lens? = all.firstOrNull { it.id == id } ?: main(true) ?: main(false)

    /** In place of [lens], when that does not open. */
    fun instead(lens: Lens): Lens = main(lens.front) ?: lens

    /** Without more than 30 a second from those with these names. */
    fun without(slow: Set<String>) =
        Lenses(all.map { lens -> if (lens.id in slow) lens.copy(rates = lens.rates.filter { it.fps <= RATE }) else lens })

    /** As the PC is told of them: "Lens and size" in docs/camera.md. */
    fun toJson(): String = buildJsonArray {
        for (lens in all) addJsonObject {
            put("id", lens.id)
            put("front", lens.front)
            put("kind", lens.kind.wire)
            put("zoom", (lens.zoom * ZOOM_UNIT).roundToInt())
            if (lens.kind == LensKind.Auto) put("least", lens.least)
            put("most", lens.most)
            if (lens.movable) put("moves", true)
            putJsonArray("sizes") { lens.sizes.forEach { add(it.height) } }
            if (lens.rates.isNotEmpty()) putJsonArray("rates") {
                for (rate in lens.rates) addJsonObject {
                    put("fps", rate.fps)
                    put("most", rate.most)
                }
            }
        }
    }.toString()
}

/** What Android says of one camera: [AndroidLenses] asks, and [lensesOf] makes sense of it. */
data class CameraFacts(
    val id: String,
    val facing: Facing,
    /** Gives ordinary pictures; not a depth sensor or the like. */
    val ordinary: Boolean,
    /** In millimetres; 0: not said. */
    val focal: Float,
    val sensorWidth: Float,
    val sensorHeight: Float,
    val orientation: Int,
    /** Sizes for an encoder, with the most pictures a second of each. */
    val sizes: List<Pair<VideoSize, Double>>,
    /** How far a part of its picture can be cut out, and whether that may be off the middle. */
    val mostCrop: Float = 1f,
    val offCentre: Boolean = false,
    /** Several in one: how far it zooms across them all, 1 being the main one. */
    val across: ClosedFloatingPointRange<Float>? = null,
    /** For one behind another: a part can be cut out of its picture there. */
    val cropsBehind: Boolean = false,
    /** The cameras behind this one, when it is several in one. */
    val behind: List<CameraFacts> = emptyList(),
    /** Pictures a second that it gives in any light. */
    val holds: List<Int> = emptyList(),
    /** Sizes that it gives at least 60 times a second in Android's high-speed sessions. */
    val fast: List<VideoSize> = emptyList(),
) {
    enum class Facing { Front, Back, Outside }

    /** Larger sees less. `null`: not known. */
    val reach: Float? = hypot(sensorWidth, sensorHeight).let { if (focal > 0 && it > 0) focal / it else null }
}

/**
 * The lenses to choose from. [listed] are the cameras in Android's order, in which the main one of a
 * side comes first. [encodes]: the video encoder can do that size at so many pictures a second.
 */
fun lensesOf(listed: List<CameraFacts>, encodes: (VideoSize, Int) -> Boolean): Lenses {
    fun sizes(camera: CameraFacts) = camera.sizes
        .filter { (size, rate) ->
            rate >= RATE - 0.5 && size.width * 9 == size.height * 16 && size.height % 18 == 0 && size.height in 360..4320 &&
                (size in VideoSize.STEPS || size.pixels > VideoSize.STEPS.last().pixels) && encodes(size, RATE)
        }
        .map { it.first }.distinct().sortedBy { it.pixels }.take(MOST_SIZES)

    /**
     * Of a camera that is opened as, or behind, [whole]: that is the one that is asked for the rate. Some phones do
     * 60 in an ordinary session and do not say so. That a camera has high-speed sessions shows that its sensor is
     * fast enough; whether it does it, [RateCheck] sees.
     */
    fun rates(camera: CameraFacts, whole: CameraFacts, sizes: List<VideoSize>) = RATES.mapNotNull { fps ->
        val listed = fps in camera.holds && fps in whole.holds
        // All sizes are for 30 already, and so for fewer.
        val most = if (fps <= RATE) sizes.last().takeIf { listed } else sizes.lastOrNull { size ->
            val can = size in camera.fast || listed && camera.sizes.any { (one, rate) -> one == size && rate >= fps - 0.5 }
            can && size.height <= FAST_LINES && encodes(size, fps)
        }
        most?.let { Rate(fps, it.height) }
    }

    val mains = HashMap<CameraFacts.Facing, CameraFacts>()
    val found = mutableListOf<Lens>()

    fun add(camera: CameraFacts, whole: CameraFacts, behind: String?) {
        val open = whole.id
        val sizes = sizes(camera).ifEmpty { return }
        if (!camera.ordinary) return
        val id = if (behind == null) open else "$open.$behind"
        // The PC keeps the person's choice by it, and takes only such a name.
        if (id.length !in 1..16 || id.any { it !in '!'..'~' }) return
        val main = mains.getOrPut(camera.facing) { camera }
        val zoom = if (main === camera) 1f else zoom(camera.reach ?: return, main.reach ?: return)
        val front = camera.facing == CameraFacts.Facing.Front
        // The same lens once more, as a part of another camera or with its edges cut off.
        if (found.any { it.front == front && abs(it.zoom - zoom) < 0.1f * zoom } && main !== camera) return
        found += Lens(
            id = id,
            front = front,
            kind = when {
                camera.facing == CameraFacts.Facing.Outside -> LensKind.Other
                main === camera -> if (front) LensKind.Front else LensKind.Main
                zoom < 0.9f -> LensKind.Wide
                zoom > 1.2f -> LensKind.Tele
                else -> LensKind.Other
            },
            zoom = zoom,
            sizes = sizes,
            camera = open,
            behind = behind,
            sensor = camera.orientation,
            wholes = if (most(camera) > ZOOM_UNIT) wholesOf(camera) else emptyList(),
            most = most(camera),
            moves = camera.offCentre && most(camera) > ZOOM_UNIT,
            rates = rates(camera, whole, sizes),
        )
    }

    /** Only where one camera reaches from the widest lens of its side to the longest. */
    fun addAuto(camera: CameraFacts) {
        val across = camera.across ?: return
        if (mains[camera.facing] !== camera) return
        val side = found.filter { it.front == (camera.facing == CameraFacts.Facing.Front) && it.kind != LensKind.Other }
        val zooms = side.map { it.zoom }
        // A little less is the maker's rounding.
        if (side.size < 2 || across.start > zooms.min() * 1.05f || across.endInclusive < zooms.max() * 0.95f) return
        val main = side.firstOrNull { it.camera == camera.id && it.behind == null } ?: return
        val id = "${camera.id}+"
        if (id.length > 16) return
        found += main.copy(
            id = id, kind = LensKind.Auto, moves = false, wholes = emptyList(),
            least = ceil(across.start * ZOOM_UNIT - 0.01f).toInt().coerceIn(20, ZOOM_UNIT),
            most = floor(across.endInclusive * ZOOM_UNIT + 0.01f).toInt().coerceIn(ZOOM_UNIT, 3000),
        )
    }
    // Whole cameras first: they open more surely than one behind another.
    listed.forEach { add(it, it, null) }
    listed.forEach { whole -> whole.behind.forEach { add(it.copy(facing = whole.facing, mostCrop = if (it.cropsBehind) it.mostCrop else 1f), whole, it.id) } }
    listed.forEach(::addAuto)
    // Back before front, each from the widest to the longest.
    return Lenses(found.sortedWith(compareBy({ it.front }, { it.kind == LensKind.Auto }, { it.zoom })).let(::few))
}

/** As far as it goes by itself. One that is several in one goes over to the next longer one behind it. */
private fun most(camera: CameraFacts): Int {
    val own = camera.reach
    val next = if (own == null) null else camera.behind.mapNotNull { it.reach }.map { it / own }.filter { it > 1.2f }.minOrNull()
    val most = minOf(8f, camera.mostCrop, next?.times(0.98f) ?: Float.MAX_VALUE)
    return (most * ZOOM_UNIT).toInt().coerceAtLeast(ZOOM_UNIT)
}

/** Never without the main ones, and then not without those that zoom by themselves. */
private fun few(all: List<Lens>): List<Lens> {
    if (all.size <= MOST_LENSES) return all
    val kept = all.sortedBy { when (it.kind) {
        LensKind.Main, LensKind.Front -> 0
        LensKind.Auto -> 1
        else -> 2
    } }.take(MOST_LENSES)
    return all.filter { it in kept }
}

/** A rectangle on the sensor, in its pixels. */
data class Part(val left: Int, val top: Int, val width: Int, val height: Int)

/**
 * The part of a sensor of [width] by [height] to cut out for [view]. It has the sensor's own shape, which every
 * camera can do; Android then takes the 16:9 in its middle, as it does of the whole. So [view]'s edges are those of
 * the 16:9 picture, and this never reaches over those of the sensor.
 */
fun partOf(width: Int, height: Int, view: CameraView): Part {
    val share = ZOOM_UNIT.toDouble() / view.zoom.coerceAtLeast(ZOOM_UNIT)
    val seenWidth = minOf(width.toDouble(), height * 16.0 / 9)
    val seenHeight = minOf(height.toDouble(), width * 9.0 / 16)
    fun start(all: Int, part: Int, seen: Double, place: Int): Int {
        val middle = all / 2.0 + place.coerceIn(-1000, 1000) / 1000.0 * seen * (1 - share) / 2
        return (middle - part / 2.0).roundToInt().coerceIn(0, all - part)
    }
    val w = (width * share).roundToInt()
    val h = (height * share).roundToInt()
    return Part(start(width, w, seenWidth, view.x), start(height, h, seenHeight, view.y), w, h)
}

/** As it is printed on phones: 2.9 is a 3, 9.6 a 10. */
private fun zoom(reach: Float, main: Float): Float {
    val exact = reach / main
    return when {
        exact >= 4 -> exact.roundToInt().toFloat()
        exact >= 2 -> (exact * 2).roundToInt() / 2f
        else -> ((exact * 10).roundToInt() / 10f).coerceAtLeast(0.1f)
    }
}

/** What the PC and [CameraView] call a zoom of 1. */
internal const val ZOOM_UNIT = 100
/** What every lens can do, and every PC takes. */
internal const val RATE = 30
private val RATES = listOf(15, 24, 30, 60)
/** The most at more than [RATE]. */
private const val FAST_LINES = 1080
private const val MOST_LENSES = 8
private const val MOST_SIZES = 12
