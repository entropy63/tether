package app.tether.phone.link

import app.tether.phone.link.Answers.flag
import app.tether.phone.link.Answers.number
import app.tether.phone.link.Answers.read
import app.tether.phone.link.Answers.text
import kotlinx.serialization.json.JsonObject

/**
 * What a wait says of this phone's camera: its switch, the last call it heard of, 0 for none, what it can send, as
 * JSON, and whether it can take a [photo] and say the time of its pictures. [sound]: it can send that too; [mute]: it
 * could, but the person has not allowed it here. Neither: an older phone.
 */
data class CameraReady(
    val on: Boolean,
    val seen: Long,
    val lenses: String = "[]",
    val tablet: Boolean = false,
    val photo: Boolean = false,
    val times: Boolean = false,
    val sound: Boolean = false,
    val mute: Boolean = false,
)

/** The device that is the PC's camera: this one, or the one of that name. */
data class ChosenCamera(val here: Boolean, val name: String)

/** The PC wants this phone's camera. [call] 0: not any more. The rest is only for opening the camera early. */
data class CameraCall(
    val call: Long,
    val lens: String? = null,
    val width: Int = 1280,
    val height: Int = 720,
    val fps: Int = 30,
    val steady: Boolean = false,
)

/**
 * Which part of its picture a lens sends. [zoom]: in hundredths, 100 is all of it. [x] and [y]: 0 in the
 * middle, 1000 at the right and lower edge, in the picture before it is turned.
 */
data class CameraView(val zoom: Int = 100, val x: Int = 0, val y: Int = 0)

/**
 * What the PC wants sent. [bitrate] is the most the video may use, in bits a second. [steady]: [fps] also in
 * dim light; otherwise it may be fewer there. [times]: the PC wants to know when each picture was taken. [sound]: it
 * wants what the microphone hears.
 */
data class CameraInfo(
    val lens: String,
    val width: Int,
    val height: Int,
    val fps: Int,
    val bitrate: Int,
    val view: CameraView = CameraView(),
    val steady: Boolean = false,
    val times: Boolean = false,
    val sound: Boolean = false,
)

/** The PC wants a photo in [call]. [photo]: its number for it. */
data class PhotoAsk(val photo: Long, val call: Long)

/** Why there is no photo. */
enum class PhotoNo(val byte: Char) {
    /** The one before is not done. */
    Busy('b'),
    Failed('f'),
    /** It was taken, and did not reach the PC. */
    Lost('l'),
}

/** What ended a wait for everything; each is `null` when it was not that. */
data class WokenAll(
    val ring: Long?,
    val paused: Boolean?,
    val camera: CameraCall?,
    /** How many downloads have finished since the last mark. */
    val downloads: DownloadsMark? = null,
)

/** Why there is no video: as a word before it has begun, as a byte at the end of it. */
enum class CameraNo(val wire: String, val byte: Char) {
    Off("off", 'o'),
    /** Android wants the person to tap a notice first. */
    Touch("touch", 't'),
    InUse("in_use", 'u'),
    Stopped("stopped", 's'),
    TooHot("too_hot", 'h'),
    Failed("failed", 'f'),
}

object CameraAnswers {
    fun wokenAll(text: String): Answer<WokenAll> = read(text) {
        val o = it as JsonObject
        WokenAll(o.number("ring"), o.flag("paused"), (o["camera"] as? JsonObject)?.let(::call), DownloadAnswers.mark(o))
    }

    fun info(text: String): Answer<CameraInfo> = read(text) {
        val o = it as JsonObject
        check(o.hasKnownSize())
        CameraInfo(
            lens = o.text("lens")!!,
            width = o.int("width"), height = o.int("height"), fps = o.int("fps"),
            bitrate = o.int("bitrate").also { bits -> check(bits in 1..MOST_BITS) },
            view = CameraView(
                zoom = (o.number("zoom") ?: 100).coerceIn(20, 3000).toInt(),
                x = (o.number("x") ?: 0).coerceIn(-1000, 1000).toInt(),
                y = (o.number("y") ?: 0).coerceIn(-1000, 1000).toInt(),
            ),
            steady = o.flag("steady") == true,
            times = o.flag("times") == true,
            sound = o.flag("sound") == true,
        )
    }

    fun photo(text: String): Answer<PhotoAsk?> = read(text) {
        (it as? JsonObject)?.let { o -> PhotoAsk(o.number("photo")!!, o.number("call")!!) }
    }

    private fun call(o: JsonObject): CameraCall {
        val call = o.number("call")!!
        check(call >= 0)
        val lens = o.text("lens")
        return if (o.hasKnownSize()) CameraCall(call, lens, o.int("width"), o.int("height"), o.int("fps"), o.flag("steady") == true)
        else CameraCall(call, lens)
    }

    /** As this phone tells its own: see "Lens and size" in docs/camera.md. */
    private fun JsonObject.hasKnownSize(): Boolean {
        val height = number("height") ?: return false
        return number("fps") in RATES && height in 360..4320 && height % 18 == 0L && number("width") == height / 9 * 16
    }

    private fun JsonObject.int(key: String) = number(key)!!.toInt()

    private val RATES = listOf(15L, 24L, 30L, 60L)
    private const val MOST_BITS = 100_000_000
}
