package app.tether.phone.screen

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlin.math.abs

/** What is asked of the PC: the picture's height and frames a second. */
data class Quality(val height: Int, val fps: Int) {
    val label: String get() = "${height}p · $fps"

    /** The most the video may use, in bits a second. The same sum as the PC's (tether-link screen.rs). */
    val bitrate: Int
        get() {
            val at30 = when (height) {
                540 -> 1_200_000
                720 -> 2_500_000
                1080 -> 5_000_000
                else -> 8_500_000
            }
            val percent = when (fps) {
                10 -> 45
                15 -> 60
                30 -> 100
                else -> 160
            }
            return at30 / 100 * percent
        }

    /** "1.1 GB an hour". */
    val perHour: String
        get() {
            // Rounded up: it is said as "at most".
            val tenths = (bitrate * 3600L / 8 + 99_999_999) / 100_000_000
            return "${tenths / 10}.${tenths % 10} GB an hour"
        }

    /** As it is asked of a PC and shown: the most that PC can, in place of 1440 lines it would refuse. */
    fun on(p1440: Boolean): Quality = copy(height = minOf(height, heights(p1440).last()))

    /**
     * [shape]: the PC's monitor is to take it, for as long as the picture is watched. [size]: the
     * same of one of the sizes Windows lists; the shape comes first.
     */
    fun ask(screen: Int?, shape: PhoneShape? = null, size: PcSize? = null): String {
        val wish = when {
            shape != null -> ""","shape":{"width":${shape.width},"height":${shape.height}}"""
            size != null -> ""","size":{"width":${size.width},"height":${size.height}}"""
            else -> ""
        }
        return """{"screen":${screen ?: "null"},"height":$height,"fps":$fps$wish}"""
    }

    companion object {
        val HEIGHTS = listOf(540, 720, 1080, 1440)
        val RATES = listOf(10, 15, 30, 60)

        /** Those there are to choose from; [p1440]: the PC says that it can. */
        fun heights(p1440: Boolean): List<Int> = if (p1440) HEIGHTS else HEIGHTS - 1440

        /** What it starts with on a network that does not count bytes, and on one that does. */
        val WIFI = Quality(720, 30)
        val METERED = Quality(540, 10)
    }
}

/** All of the phone's screen lying down, in pixels. */
data class PhoneShape(val width: Int, val height: Int)

/** A resolution of one of the PC's screens. */
data class PcSize(val width: Int, val height: Int) {
    val words: String get() = "$width x $height"

    /** The same proportions, but for the rounding there is in 1366 x 768. */
    fun isLike(other: PcSize): Boolean {
        val a = width.toLong() * other.height
        val b = other.width.toLong() * height
        return abs(a - b) * 100 <= maxOf(a, b)
    }
}

/** [saved]: the one Windows goes back to. [own]: the one the monitor is made for. */
data class ListedSize(val size: PcSize, val saved: Boolean = false, val own: Boolean = false)

/** What a screen of the PC can be set to, the biggest first, or [why] it cannot. */
data class PcSizes(val list: List<ListedSize> = emptyList(), val why: ShapeNow? = null) {
    companion object {
        /** The PC names no more (tether-link screen.rs). */
        const val MOST = 24
    }
}

/** What came of the wish for the phone's shape or for another size (tether-link screen.rs). */
enum class ShapeNow(val wire: String) {
    Matched("matched"),

    /** New to that monitor: it goes back by itself unless it is kept. */
    Trial("trial"),

    /** Something is in full screen on the PC. */
    Busy("busy"),

    /** Another program has changed the PC's screens for a while. */
    Borrowed("borrowed"),
    Failed("failed"),

    /** Two screens show the same picture. */
    Duplicated("duplicated"),

    /** The screen stands on its side. */
    Turned("turned"),

    /** The PC's screens are not back from the last time yet. */
    Waiting("waiting"),

    /** Another device has chosen a size just now. */
    Overtaken("overtaken"),
}

/** [x], [y], [width] and [height] are its place on the PC's desktop, in pixels. */
data class PcScreen(
    val id: Int,
    val name: String,
    val primary: Boolean,
    val x: Int = 0,
    val y: Int = 0,
    val width: Int = 0,
    val height: Int = 0,
)

/**
 * The screens there are, which one is sent and how big its pictures are. [shape] is `null`
 * when the monitor has its own.
 */
data class ScreenInfo(
    val screens: List<PcScreen>,
    val screen: Int,
    val width: Int,
    val height: Int,
    val shape: ShapeNow? = null,
    /** The seconds left of a trial, by the PC's clock. */
    val trialLeft: Int? = null,
) {
    companion object {
        fun parse(o: JsonObject): ScreenInfo? = runCatching {
            fun JsonObject.number(key: String) = getValue(key).jsonPrimitive.intOrNull!!
            ScreenInfo(
                screens = o.getValue("screens").jsonArray.map {
                    val s = it.jsonObject
                    PcScreen(
                        s.number("id"),
                        s.getValue("name").jsonPrimitive.content,
                        s.getValue("primary").jsonPrimitive.booleanOrNull == true,
                        x = s["x"]?.jsonPrimitive?.intOrNull ?: 0,
                        y = s["y"]?.jsonPrimitive?.intOrNull ?: 0,
                        width = s["width"]?.jsonPrimitive?.intOrNull ?: 0,
                        height = s["height"]?.jsonPrimitive?.intOrNull ?: 0,
                    )
                },
                screen = o.number("screen"),
                width = o.number("width"),
                height = o.number("height"),
                shape = o["shape"]?.jsonPrimitive?.content?.let { said -> ShapeNow.entries.firstOrNull { it.wire == said } },
                trialLeft = o["trial_left"]?.jsonPrimitive?.intOrNull,
            ).takeIf { it.width in 2..8192 && it.height in 2..8192 }
        }.getOrNull()

        fun parse(json: String): ScreenInfo? =
            runCatching { parse(Json.parseToJsonElement(json).jsonObject) }.getOrNull()
    }
}

/** One packet of the video stream (crates/tether-jni/src/screen.rs). */
sealed interface ScreenPacket {
    /** [data] is the whole packet; the H.264 picture starts at its second byte. */
    class Picture(val key: Boolean, val data: ByteArray) : ScreenPacket
    data class Hidden(val hidden: Boolean) : ScreenPacket
    data object Beat : ScreenPacket
    /** [blind]: the PC found nothing to see, its screen off or its lid closed. */
    data class End(val stopped: Boolean, val blind: Boolean = false) : ScreenPacket
    data class Sizes(val info: ScreenInfo) : ScreenPacket

    /** In parts of the screen, 0 to 1; `null` when the pointer is on another one. */
    data class Pointer(val at: Pair<Float, Float>?) : ScreenPacket

    companion object {
        fun parse(data: ByteArray): ScreenPacket? {
            if (data.isEmpty()) return null
            val second = data.getOrNull(1)?.toInt()
            return when (data[0].toInt()) {
                1 -> Picture(false, data)
                2 -> Picture(true, data)
                3 -> Hidden(second == 'h'.code)
                5 -> End(second == 's'.code, second == 'b'.code)
                6 -> ScreenInfo.parse(data.decodeToString(1, data.size))?.let(::Sizes) ?: Beat
                8 -> Pointer(
                    if (data.size < 5) {
                        null
                    } else {
                        fun part(at: Int) =
                            ((data[at].toInt() and 0xff) shl 8 or (data[at + 1].toInt() and 0xff)) / 65535f
                        part(1) to part(3)
                    },
                )
                else -> Beat
            }
        }
    }
}
