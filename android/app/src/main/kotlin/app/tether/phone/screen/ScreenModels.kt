package app.tether.phone.screen

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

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

    fun ask(screen: Int?): String = """{"screen":${screen ?: "null"},"height":$height,"fps":$fps}"""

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

/** The screens there are, which one is sent and how big its pictures are. */
data class ScreenInfo(val screens: List<PcScreen>, val screen: Int, val width: Int, val height: Int) {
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
