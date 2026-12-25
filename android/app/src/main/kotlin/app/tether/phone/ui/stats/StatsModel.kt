package app.tether.phone.ui.stats

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.tether.phone.link.Answer
import app.tether.phone.link.PcStats
import app.tether.phone.link.Usage
import java.util.Locale
import kotlin.math.roundToInt

data class StatsUi(
    val reading: Boolean = false,
    val stats: PcStats? = null,
    /** Wall time of [stats]. */
    val readAt: Long? = null,
    val failed: Boolean = false,
)

/**
 * One visit to the Stats tab. The PC is read once when it can be, and again only when
 * asked: no timer, nothing in the background.
 */
class StatsModel(private val read: suspend () -> Answer<PcStats>, private val wallTime: () -> Long) {
    var ui by mutableStateOf(StatsUi())
        private set
    private var asked = false

    /** The PC is there. Reads only the first time. */
    suspend fun opened() {
        if (!asked) readNow()
    }

    suspend fun readNow() {
        if (ui.reading) return
        asked = true
        ui = ui.copy(reading = true, failed = false)
        ui = when (val answer = read()) {
            is Answer.Ok -> StatsUi(stats = answer.value, readAt = wallTime())
            is Answer.Error -> ui.copy(reading = false, failed = true)
        }
    }
}

/** One card with a bar: a part of the PC. */
data class Gauge(val title: String, val percent: Int?, val detail: String?)

private const val KB = 1024.0
private const val MB = KB * 1024
private const val GB = MB * 1024

/** Gigabytes with one decimal below 100, and none where it would be `.0`. */
private fun gigabytes(bytes: Long): String {
    val value = bytes / GB
    val text = String.format(Locale.ROOT, if (value < 100) "%.1f" else "%.0f", value)
    return text.removeSuffix(".0")
}

fun speed(bytesPerSecond: Long): String = if (bytesPerSecond < MB / 10) {
    "${(bytesPerSecond / KB).roundToInt()} KB/s"
} else {
    String.format(Locale.ROOT, "%.1f MB/s", bytesPerSecond / MB)
}

fun uptime(seconds: Long): String {
    val minutes = seconds / 60
    val hours = minutes / 60
    val days = hours / 24
    return when {
        days > 0 -> "$days d ${hours % 24} h"
        hours > 0 -> "$hours h ${minutes % 60} min"
        else -> "$minutes min"
    }
}

private fun joined(vararg parts: String?) = parts.filterNotNull().joinToString(" · ").ifEmpty { null }

private fun percentOf(usage: Usage) = (usage.used * 100.0 / usage.total).roundToInt().coerceIn(0, 100)

/** What the PC could not tell is left out, never shown as zero. */
fun gauges(stats: PcStats): List<Gauge> = buildList {
    val clock = stats.cpuMhz?.let { String.format(Locale.ROOT, "%.1f GHz", it / 1000.0) }
    val processor = joined(clock, stats.cpuCelsius?.let { "$it °C" })
    if (stats.cpuPercent != null || processor != null) add(Gauge("Processor", stats.cpuPercent, processor))

    stats.memory?.takeIf { it.total > 0 }?.let {
        add(Gauge("Memory", percentOf(it), "${gigabytes(it.used)} of ${gigabytes(it.total)} GB used"))
    }

    val graphics = joined(stats.gpuName, stats.gpuCelsius?.let { "$it °C" })
    if (stats.gpuPercent != null || graphics != null) add(Gauge("Graphics", stats.gpuPercent, graphics))

    stats.disk?.takeIf { it.total > 0 }?.let { disk ->
        val detail = "${gigabytes(disk.used)} GB of ${gigabytes(disk.total)} GB used"
        add(Gauge(listOfNotNull("Disk", stats.diskName).joinToString(" "), percentOf(disk), detail))
    }
}
