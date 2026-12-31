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
    /** The minute that ends with [stats]. */
    val history: StatsHistory = StatsHistory(),
)

/** One visit to the Stats tab. The PC is read about once a second while [live] runs. */
class StatsModel(
    private val read: suspend () -> Answer<PcStats>,
    private val wallTime: () -> Long,
    /** Goes on while the phone sleeps, and never jumps. */
    private val clock: () -> Long,
) {
    var ui by mutableStateOf(StatsUi())
        private set
    private val history = ui.history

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
                        history.add(clock(), answer.value)
                        ui = StatsUi(stats = answer.value, readAt = wallTime(), fresh = true, history = history)
                        // An answer takes about half a second, so this is about one a second.
                        delay(AGAIN_MS)
                    }
                    is Answer.Error -> {
                        history.pause()
                        ui = ui.copy(fresh = false, failed = true)
                        delay(RETRY_MS)
                    }
                }
            }
        } finally {
            history.pause()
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

enum class Part { Processor, Graphics, Memory }

/** One card with a ring: a part of the PC. */
data class Gauge(
    val part: Part,
    val title: String,
    /** `null` keeps the place of the number while the PC cannot tell, so nothing jumps. */
    val percent: Int?,
    val detail: String?,
    /** The graphics card's own name, where several have to be told apart. */
    val name: String? = null,
    /** Shown beside the title in place of the temperature below: "Hot, 88 °C". */
    val badge: String? = null,
    val level: HeatLevel = HeatLevel.Normal,
)

/** How hot each part has been, as [StatsHistory] knows it. */
data class Levels(val processor: HeatLevel = HeatLevel.Normal, val cards: List<HeatLevel> = emptyList())

fun StatsHistory.levels() = Levels(processorWatch.level, cards.map { it.watch.level })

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

/** The parts below the title, the first with a capital letter. */
private fun line(vararg parts: String?) = joined(*parts)?.replaceFirstChar(Char::uppercaseChar)

/** The temperature as part of the line below, or as the badge once it is too high. */
private fun heat(celsius: Int?, level: HeatLevel, missing: String?): Pair<String?, String?> = when {
    level == HeatLevel.Normal -> (celsius?.let { "$it °C" } ?: missing) to null
    // Left out once, it is still hot.
    else -> null to (celsius?.let { "${level.word}, $it °C" } ?: level.word)
}

/** What the PC could not tell is left out or said to be unavailable, never shown as zero. */
fun gauges(stats: PcStats, levels: Levels = Levels()): List<Gauge> = buildList {
    // A PC that lists cards or drives also says what it cannot tell.
    val full = stats.gpus.isNotEmpty() || stats.disks.isNotEmpty()
    val missing = "temperature not available".takeIf { full }

    val clock = stats.cpuMhz?.let { String.format(Locale.ROOT, "%.1f GHz", it / 1000.0) }
    val (warm, hot) = heat(stats.cpuCelsius, levels.processor, missing)
    val processor = line(clock, warm)
    if (stats.cpuPercent != null || processor != null || hot != null) {
        add(
            Gauge(
                Part.Processor, "Processor", stats.cpuPercent, processor,
                badge = hot, level = levels.processor,
            ),
        )
    }

    val cards = cardsOf(stats)
    cards.forEachIndexed { index, card ->
        val level = levels.cards.getOrElse(index) { HeatLevel.Normal }
        val (cool, badge) = heat(card.celsius, level, missing)
        val memory = card.memory?.takeIf { it.total > 0 }?.let { "memory ${memoryText(it)}" }
            ?: "memory not available".takeIf { full }
        add(
            Gauge(
                Part.Graphics, graphicsTitle(index, cards.size), card.percent, line(cool, memory),
                name = card.name.takeIf { cards.size > 1 && it.isNotBlank() },
                badge = badge, level = level,
            ),
        )
    }

    stats.memory?.takeIf { it.total > 0 }?.let {
        add(Gauge(Part.Memory, "Memory", percentOf(it), "${memoryText(it)} used"))
    }
}

fun graphicsTitle(index: Int, of: Int) = if (of > 1) "Graphics ${index + 1}" else "Graphics"

/** A drive's row: its name, how full, and how busy. An older PC tells only of the drive Windows is on. */
data class DiskRow(val name: String, val space: String, val full: Int?, val activity: String?)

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
}.ifEmpty {
    stats.disk?.takeIf { it.total > 0 }?.let {
        listOf(DiskRow(stats.diskName ?: "Windows", "${memoryText(it)} used", percentOf(it), null))
    }.orEmpty()
}
