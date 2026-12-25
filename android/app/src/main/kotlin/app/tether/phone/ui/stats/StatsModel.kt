package app.tether.phone.ui.stats

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.tether.phone.link.Answer
import app.tether.phone.link.PcStats
import app.tether.phone.link.Usage
import java.util.Locale
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

data class StatsUi(
    val stats: PcStats? = null,
    /** Wall time of [stats]. */
    val readAt: Long? = null,
    /** [stats] is from the last second or two. Otherwise the screen says it is old. */
    val fresh: Boolean = false,
    val failed: Boolean = false,
)

/** One visit to the Stats tab. The PC is read about once a second while [live] runs. */
class StatsModel(private val read: suspend () -> Answer<PcStats>, private val wallTime: () -> Long) {
    var ui by mutableStateOf(StatsUi())
        private set

    /** Until cancelled. One request at a time: the next waits for the answer. */
    suspend fun live(): Unit = coroutineScope {
        try {
            while (true) {
                val late = launch {
                    delay(STALE_AFTER_MS)
                    ui = ui.copy(fresh = false)
                }
                val answer = read()
                late.cancel()
                ensureActive()
                when (answer) {
                    is Answer.Ok -> {
                        ui = StatsUi(stats = answer.value, readAt = wallTime(), fresh = true)
                        // An answer takes about half a second, so this is about one a second.
                        delay(AGAIN_MS)
                    }
                    is Answer.Error -> {
                        ui = ui.copy(fresh = false, failed = true)
                        delay(RETRY_MS)
                    }
                }
            }
        } finally {
            // Whatever stays on the screen from here on is old.
            ui = ui.copy(fresh = false)
        }
    }

    companion object {
        const val AGAIN_MS = 600L
        const val RETRY_MS = 2_000L
        const val STALE_AFTER_MS = 3_000L
    }
}

/** One card with a bar: a part of the PC. */
data class Gauge(
    val title: String,
    val percent: Int?,
    val detail: String?,
    /** Keeps the place of the number and bar while the PC cannot tell, so nothing jumps. */
    val keeps: Boolean = false,
)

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

private fun memoryText(usage: Usage) = "${gigabytes(usage.used)} of ${gigabytes(usage.total)} GB"

/** What the PC could not tell is left out or said to be unavailable, never shown as zero. */
fun gauges(stats: PcStats): List<Gauge> = buildList {
    // A PC that lists cards or drives: its parts keep their places from reading to reading.
    val full = stats.gpus.isNotEmpty() || stats.disks.isNotEmpty()
    val clock = stats.cpuMhz?.let { String.format(Locale.ROOT, "%.1f GHz", it / 1000.0) }
    val heat = stats.cpuCelsius?.let { "$it °C" } ?: "temperature not available".takeIf { full }
    val processor = joined(clock, heat)
    if (stats.cpuPercent != null || processor != null) add(Gauge("Processor", stats.cpuPercent, processor, full))

    stats.memory?.takeIf { it.total > 0 }?.let {
        add(Gauge("Memory", percentOf(it), "${memoryText(it)} used", full))
    }

    if (stats.gpus.isEmpty()) {
        val graphics = joined(stats.gpuName, stats.gpuCelsius?.let { "$it °C" })
        if (stats.gpuPercent != null || graphics != null) add(Gauge("Graphics", stats.gpuPercent, graphics))
    }
    stats.gpus.forEachIndexed { index, gpu ->
        val title = if (stats.gpus.size > 1) "Graphics ${index + 1}" else "Graphics"
        val temperature = gpu.celsius?.let { "$it °C" } ?: "temperature not available"
        val memory = gpu.memory?.takeIf { it.total > 0 }?.let { "memory ${memoryText(it)}" } ?: "memory not available"
        add(Gauge(title, gpu.percent, listOfNotNull(gpu.name.ifBlank { null }, temperature, memory).joinToString(" · "), true))
    }

    if (stats.disks.isEmpty()) {
        stats.disk?.takeIf { it.total > 0 }?.let { disk ->
            val detail = "${gigabytes(disk.used)} GB of ${gigabytes(disk.total)} GB used"
            add(Gauge(listOfNotNull("Disk", stats.diskName).joinToString(" "), percentOf(disk), detail))
        }
    }
}

/** A drive's row: its name, how full, and how busy. */
data class DiskRow(val name: String, val space: String, val full: Int?, val activity: String)

fun diskRows(stats: PcStats): List<DiskRow> = stats.disks.map { disk ->
    val space = disk.space?.takeIf { it.total > 0 }
    val busy = disk.activePercent?.let { "Busy $it%" }
    val read = disk.read?.let { "read ${speed(it)}" }
    val write = disk.write?.let { "write ${speed(it)}" }
    DiskRow(
        disk.name,
        space?.let { "${memoryText(it)} used" } ?: "Space not available",
        space?.let(::percentOf),
        joined(busy, read, write) ?: "Activity not available",
    )
}
