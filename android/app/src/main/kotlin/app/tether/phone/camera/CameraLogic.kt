package app.tether.phone.camera

import android.os.PowerManager
import java.io.File

/** Quarter turns to the right that make the sensor's picture upright. */
fun quarterTurns(sensor: Int, device: Int, front: Boolean): Int {
    val turned = if (front) sensor - device else sensor + device
    return Math.floorMod(turned, 360) / 90
}

/** The nearest quarter of what Android's orientation listener says; its -1, lying flat, keeps [last]. */
fun deviceQuarter(degrees: Int, last: Int): Int = if (degrees < 0) last else (degrees + 45) / 90 * 90 % 360

enum class Heat {
    Fine,
    /** One size smaller. */
    Warm,
    /** And fewer pictures. */
    Hot,
    /** No camera until it is cooler. */
    Critical,
}

fun heatOf(thermalStatus: Int): Heat = when {
    thermalStatus >= PowerManager.THERMAL_STATUS_CRITICAL -> Heat.Critical
    thermalStatus == PowerManager.THERMAL_STATUS_SEVERE -> Heat.Hot
    thermalStatus == PowerManager.THERMAL_STATUS_MODERATE -> Heat.Warm
    else -> Heat.Fine
}

/** What the camera and the encoder are to make. [bitrate] is in bits a second. */
data class Video(val size: VideoSize, val fps: Int, val bitrate: Int)

private fun bitrate(size: VideoSize) = 1_000_000 * when {
    size.height <= 360 -> 1
    size.height <= 540 -> 2
    size.height <= 720 -> 4
    size.height <= 1080 -> 8
    size.height <= 1440 -> 14
    else -> 28
}

/** [wanted] and [most] bits a second are what the PC takes; the lens may not have it, and heat makes it less. */
fun videoFor(lens: Lens, wanted: VideoSize, most: Int, heat: Heat): Video {
    val size = lens.fit(wanted).let { if (heat == Heat.Fine) it else lens.below(it) }
    return Video(size, if (heat >= Heat.Hot) 15 else 30, minOf(bitrate(size), most))
}

/** The pictures on their way to the PC: those it has not yet said it has taken. */
class SendWindow(fps: Int) {
    private val limit = maxOf(fps * 2 / 5, 4)
    private var away = 0

    fun sent() {
        away++
    }

    fun shown(count: Int) {
        away = (away - count).coerceAtLeast(0)
    }

    val full get() = away >= limit
    val half get() = away <= limit / 2
}

/**
 * What became of the last calls, to find out why a camera did not start: times, steps and Android's
 * own names for errors, nothing else. Read with `dumpsys activity service`, see [CameraService].
 */
class CameraRecord(private val file: File, private val now: () -> Long = System::currentTimeMillis) {
    private val lines = ArrayDeque(runCatching { file.readLines() }.getOrDefault(emptyList()).takeLast(MOST))

    @Synchronized
    fun add(call: Long, sinceCall: Long, what: String, error: String = "") {
        val said = "$what $error".map { if (it.isISOControl()) ' ' else it }.joinToString("").trim().take(60)
        lines.addLast("${now()} $call +$sinceCall ms: $said")
        while (lines.size > MOST) lines.removeFirst()
        // Without room on the disk there is no record, and the camera goes on.
        runCatching { file.writeText(lines.joinToString("\n")) }
    }

    @Synchronized
    fun text(): String = lines.joinToString("\n")

    private companion object {
        const val MOST = 100
    }
}
