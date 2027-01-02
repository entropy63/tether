package app.tether.phone.ui.clip

import app.tether.phone.clip.ClipAccess
import app.tether.phone.clip.ClipItem
import app.tether.phone.clip.ClipKind
import app.tether.phone.clip.ClipTab
import app.tether.phone.clip.SyncStatus
import app.tether.phone.clip.transferred
import app.tether.phone.ui.ThisDevice
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit
import java.util.Locale

/** What the clipboard screen says and decides, apart from how it looks. */

/** Rows asked for at first, and each time more are needed. */
const val PAGE = 50

/** How long a shown password stays. */
const val SHOWN_FOR_MS = 8_000L

const val DOTS = "••••••••••••"

fun ago(then: Long, now: Long, zone: ZoneId = ZoneId.systemDefault(), locale: Locale = Locale.getDefault()): String {
    val seconds = (now - then) / 1000
    if (seconds < 60) return "just now"
    if (seconds < 3600) return "${seconds / 60} min ago"
    val day = Instant.ofEpochMilli(then).atZone(zone).toLocalDate()
    val today = Instant.ofEpochMilli(now).atZone(zone).toLocalDate()
    val days = ChronoUnit.DAYS.between(day, today)
    return when {
        days <= 0 -> "${seconds / 3600} h ago"
        days == 1L -> "yesterday"
        days < 7 -> "$days days ago"
        else -> DateTimeFormatter.ofPattern(if (day.year == today.year) "d MMM" else "d MMM yyyy", locale).format(day)
    }
}

/** 214 KB, 1.2 MB, 14 MB. */
fun sizeText(bytes: Long): String {
    if (bytes < 1024) return "$bytes B"
    var value = bytes / 1024.0
    var unit = 0
    val units = listOf("KB", "MB", "GB", "TB")
    while (value >= 1023.5 && unit < units.lastIndex) {
        value /= 1024
        unit++
    }
    val whole = unit == 0 || value >= 9.95
    val number = if (whole) "%.0f".format(Locale.ROOT, value) else "%.1f".format(Locale.ROOT, value).removeSuffix(".0")
    return "$number ${units[unit]}"
}

data class RowText(
    val title: String,
    val meta: String,
    /** "Password" or "Private", for copies marked private. */
    val tag: String?,
    /** [title] is dots standing in for hidden text. */
    val hidden: Boolean,
)

/**
 * The two lines of a row. [shown] is the content of a private copy when it may be seen:
 * asked for with Show, or dots turned off.
 */
fun rowText(
    item: ClipItem,
    tab: ClipTab,
    dots: Boolean,
    shown: String?,
    now: Long,
    zone: ZoneId = ZoneId.systemDefault(),
    locale: Locale = Locale.getDefault(),
): RowText {
    val hidden = item.private && shown == null && dots
    val kindName = when (item.kind) {
        ClipKind.Text -> "Blank text"
        ClipKind.Photo -> "Picture"
        ClipKind.Video -> "Video"
        ClipKind.File -> "File"
    }
    val body = when {
        !item.private -> item.preview.ifBlank { kindName }
        shown != null -> shown
        hidden -> DOTS
        // Dots are off and the content is still being read (or is on the PC).
        else -> "Private copy"
    }
    val source = when {
        item.away -> "On PC"
        item.from != null -> item.from
        item.fromPhone -> ThisDevice.title
        else -> "PC"
    }
    val size = buildList {
        if (item.fileCount > 1) add("${item.fileCount} files")
        when {
            item.kind == ClipKind.Text -> {}
            item.fileBytes > 0 -> add(sizeText(item.fileBytes))
            item.width > 0 && item.height > 0 -> add("${item.width} × ${item.height}")
        }
    }
    val place = if (item.transferred) listOfNotNull(item.folder?.let { "in $it" }) else emptyList()
    val meta = (listOf(source, ago(item.copied, now, zone, locale)) + size + place).joinToString(" · ")
    val tag = if (!item.private) null else if (item.kind == ClipKind.Text) "Password" else "Private"
    // A saved text with a name is known by its name; the text itself goes below.
    val name = item.title?.takeIf { tab == ClipTab.Saved && it.isNotBlank() }
    return if (name != null) RowText(name, body, tag, hidden = false) else RowText(body, meta, tag, hidden)
}

/** One ticked row, remembered even while a search hides it. */
data class Tick(
    val id: String,
    val text: Boolean,
    val saved: Boolean,
    val away: Boolean,
    /** A file that came over from the PC: it has a folder to be shown in. */
    val file: Boolean = false,
)

/** The ticked rows, in the order they were ticked. */
data class Selection(val ticks: List<Tick> = emptyList()) {
    val size get() = ticks.size
    private val texts get() = ticks.filter { it.text }

    fun has(id: String) = ticks.any { it.id == id }

    fun toggle(item: ClipItem): Selection = if (has(item.id)) {
        Selection(ticks.filter { it.id != item.id })
    } else {
        Selection(ticks + Tick(item.id, item.kind == ClipKind.Text, item.saved, item.away, item.transferred))
    }

    /** Where a ticked text lands when copied together; `null` for anything else. */
    fun number(id: String): Int? = texts.indexOfFirst { it.id == id }.takeIf { it >= 0 }?.plus(1)

    /** What Copy puts on the clipboard: one item of any kind, or the texts in order. */
    val copyIds: List<String>
        get() = if (size == 1) ticks.filter { !it.away }.map { it.id } else texts.map { it.id }

    /** `null` when nothing ticked can be copied. */
    val copyLabel: String?
        get() {
            val count = copyIds.size
            return when {
                count == 0 -> null
                size == 1 -> "Copy"
                count == size -> "Copy $count together"
                count == 1 -> "Copy 1 text"
                else -> "Copy $count texts together"
            }
        }

    /** The one transferred file ticked, which "Show in folder" is about. */
    val folderId: String? get() = ticks.singleOrNull()?.takeIf { it.file }?.id

    /** Texts not yet in Saved. */
    val keepIds: List<String> get() = ticks.filter { it.text && !it.saved }.map { it.id }

    /** Drop rows that are gone. Only for a list known to be the whole tab. */
    fun only(ids: Set<String>): Selection = Selection(ticks.filter { it.id in ids })
}

enum class Tone { Ok, Quiet, Warn, Danger }

data class Chip(val text: String, val tone: Tone)

fun chip(status: SyncStatus): Chip = when (status) {
    SyncStatus.Synced -> Chip("Synced", Tone.Ok)
    SyncStatus.Off -> Chip("Sync off", Tone.Warn)
    SyncStatus.NoLocalNetwork -> Chip("No access", Tone.Warn)
    SyncStatus.Waiting -> Chip("Waiting", Tone.Quiet)
    SyncStatus.Connecting -> Chip("Connecting", Tone.Quiet)
    SyncStatus.OffOnPc -> Chip("Off on PC", Tone.Warn)
    SyncStatus.NotPaired -> Chip("Not paired", Tone.Quiet)
    SyncStatus.Mismatch -> Chip("Update needed", Tone.Warn)
    SyncStatus.Locked -> Chip("Locked", Tone.Danger)
}

/** Whether asking the PC for content can work at all. */
fun canTransfer(status: SyncStatus): Boolean =
    status == SyncStatus.Synced || status == SyncStatus.Connecting || status == SyncStatus.Waiting

/** What is missing for background sync; an empty list hides the setup card. */
enum class SetupItem { LogAgain, ReadLogs, Overlay, Battery, Notifications, Noticer }

fun setupItems(access: ClipAccess): List<SetupItem> = buildList {
    // Offered only while the log route is not working. With the accessibility service on,
    // the log is not used.
    if (!access.noticing && !(access.readLogsGranted && access.logsFlowing)) {
        // Android forgets "allow log access" at every restart.
        if (access.readLogsGranted && !access.logsFlowing) add(SetupItem.LogAgain)
        add(SetupItem.Noticer)
        if (!access.readLogsGranted) add(SetupItem.ReadLogs)
    }
    if (!access.overlay) add(SetupItem.Overlay)
    if (!access.batteryExempt) add(SetupItem.Battery)
    if (!access.notifications) add(SetupItem.Notifications)
}
