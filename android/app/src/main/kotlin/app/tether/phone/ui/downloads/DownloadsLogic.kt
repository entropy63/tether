package app.tether.phone.ui.downloads

import app.tether.phone.link.DeskUi
import app.tether.phone.link.Download
import app.tether.phone.link.DownloadState
import app.tether.phone.link.DownloadsAre
import app.tether.phone.link.DownloadsList
import app.tether.phone.link.UnpackState
import java.util.Locale

private val UNITS = listOf("B", "KB", "MB", "GB", "TB")

/** The number in the unit that fits it, with one digit after the point from GB on, or always with [fine]. */
private fun scaled(bytes: Long, fine: Boolean): Pair<Double, Int> {
    var value = bytes.coerceAtLeast(0).toDouble()
    var unit = 0
    while (unit < UNITS.lastIndex && value >= if (fine || unit >= 2) 1023.95 else 1023.5) {
        value /= 1024
        unit++
    }
    return value to unit
}

private fun number(value: Double, unit: Int, fine: Boolean): String =
    (if (unit >= 3 || fine && unit == 2) "%.1f" else "%.0f").format(Locale.ROOT, value)

/** 48 MB, 1.4 GB. */
fun bytesText(bytes: Long): String {
    val (value, unit) = scaled(bytes, fine = false)
    return "${number(value, unit, false)} ${UNITS[unit]}"
}

/** 18.4 MB/s. */
fun speedText(each: Long): String {
    val (value, unit) = scaled(each, fine = true)
    return "${number(value, unit, true)} ${UNITS[unit]}/s"
}

/** 3.3 of 6.0 GB, 610 MB of 1.8 GB. */
fun ofText(done: Long, size: Long): String {
    val first = bytesText(done.coerceAtMost(size))
    val all = bytesText(size)
    return if (first.substringAfter(' ') == all.substringAfter(' ')) "${first.substringBefore(' ')} of $all" else "$first of $all"
}

/** 40 s left, 2 min left, 3 h 10 min left. */
fun leftText(seconds: Long): String {
    val minutes = (seconds + 59) / 60
    return when {
        seconds < 60 -> "$seconds s left"
        minutes < 60 -> "$minutes min left"
        minutes < 48 * 60 -> "${minutes / 60} h" + (if (minutes % 60 > 0) " ${minutes % 60} min" else "") + " left"
        else -> "${minutes / (24 * 60)} days left"
    }
}

/** Very large text breaks in the middle: a number stays with what it counts. */
fun unbroken(text: String): String =
    text.replace(Regex("(?<=\\d) (?=[KMGT]?B|min|h|s )"), "\u00A0").replace("B/s", "B/\u2060s")

/** What stands for a name the PC does not know yet. */
fun nameOf(download: Download): String = download.name.ifBlank { "New download" }

/** What stands under a name on the page: a word that says how it is, and the rest. */
fun rowText(row: Download): Pair<String, String> {
    val size = row.size
    val sizes = if (size != null) ofText(row.done, size) else bytesText(row.done)
    if (row.unpacking) {
        return if (row.unpack?.state == UnpackState.Waiting) "Waiting to unpack" to ""
        else "Unpacking" to (row.unpack?.percent?.let { "$it%" } ?: "")
    }
    return when (row.state) {
        DownloadState.Downloading -> "" to listOfNotNull(
            sizes, row.speed?.let(::speedText), row.secondsLeft?.let(::leftText),
        ).joinToString(" · ")
        DownloadState.Waiting -> "Waiting" to when {
            row.done > 0 -> sizes
            size != null -> bytesText(size)
            else -> ""
        }
        DownloadState.Paused -> "Paused" to sizes
        DownloadState.Failed -> "Failed" to "at $sizes"
        DownloadState.Finished -> "Finished" to (size?.let(::bytesText) ?: bytesText(row.done))
        DownloadState.Unknown -> "Something new" to sizes
    }
}

/** What stands under the name of a finished one. */
fun doneText(row: Download): String = listOfNotNull(
    bytesText(row.size ?: row.done),
    when {
        row.uploading -> "Uploading" + (row.upSpeed?.let { " " + speedText(it) } ?: "")
        row.unpack?.state == UnpackState.Done -> "unpacked"
        row.unpack?.state == UnpackState.Failed -> "not unpacked"
        row.canUnpack -> "can be unpacked"
        else -> null
    },
).joinToString(" · ")

/** The page while there is no list to show. */
data class Quiet(val title: String, val more: String = "", val canStart: Boolean = false)

fun quiet(list: DownloadsList?, ui: DeskUi, pc: String, online: Boolean): Quiet? = when {
    !online -> Quiet("Can't reach $pc", "The downloads show here as soon as it is back.")
    list == null -> Quiet("Asking $pc…")
    else -> when (list.are) {
        DownloadsAre.Listed ->
            if (list.rows.isEmpty() && list.finished == 0 && !list.more) {
                Quiet("Nothing downloaded yet", "Add a link here, or share one from your browser to Tether.")
            } else null
        DownloadsAre.Off -> Quiet("Downloads are off on $pc", "To turn them on, open Tether on $pc and go to Phones, then Downloads.")
        DownloadsAre.NotRunning ->
            if (list.starting || ui.starting) Quiet("Starting…", "Gopeed Custom starts on $pc. That takes some seconds.")
            else Quiet(
                "Gopeed Custom is not running",
                "It makes the downloads on $pc. After it starts, unfinished downloads may be paused.",
                canStart = true,
            )
        DownloadsAre.NoGopeed -> Quiet("Gopeed Custom not found", "It is not on $pc, or another program is in its place. Tether on $pc says more, under Phones.")
        DownloadsAre.NoAnswer -> Quiet("Gopeed Custom does not answer", "It runs on $pc, but says nothing. This page goes on trying.")
        DownloadsAre.DoorClosed -> Quiet("Gopeed Custom does not let Tether in", "On $pc, turn on Tether in its settings, or update it.")
        DownloadsAre.Unknown -> Quiet("Something went wrong on $pc", "This page goes on trying.")
    }
}
