package app.tether.phone.clip

/** What the clipboard screen shows and can ask for. Nothing here is ever logged. */

enum class ClipKind { Text, Photo, Video, File }

enum class ClipTab(val wire: String) { History("history"), Saved("saved") }

data class ClipItem(
    val id: String,
    val kind: ClipKind,
    /** Marked private by the app it was copied from (password managers). */
    val private: Boolean,
    val saved: Boolean,
    /** Name of a saved text. */
    val title: String?,
    /** When it was last copied, milliseconds since 1970. */
    val copied: Long,
    /** Start of the text or the file names, on one line. Empty when [private]. */
    val preview: String,
    val width: Int,
    val height: Int,
    val fileCount: Int,
    val fileBytes: Long,
    /** Copied on this phone (otherwise on the PC). */
    val fromPhone: Boolean,
    /** The content is still on the PC: offer Transfer. */
    val away: Boolean,
    val hasThumb: Boolean,
    /** Where its files were saved on this phone, if they were. */
    val folder: String? = null,
    /** The name of the device it was copied on, when that is neither this one nor the PC. */
    val from: String? = null,
)

/** A file that came over from another device and is on the phone now: a tap opens it. */
val ClipItem.transferred: Boolean get() = !away && !fromPhone && fileCount > 0

data class ClipPage(val items: List<ClipItem>, val total: Int)

sealed interface ClipContent {
    data class Text(val text: String) : ClipContent {
        override fun toString() = "Text"
    }

    data class Image(val width: Int, val height: Int) : ClipContent

    data class Files(val paths: List<String>) : ClipContent {
        override fun toString() = "Files"
    }
}

/** Where sync stands, for the chip and banners on the clipboard screen. */
enum class SyncStatus {
    /** The switch on this phone is off. */
    Off,
    /** Android no longer lets Tether reach the home network. */
    NoLocalNetwork,
    /** No PC is paired: history stays on this phone. */
    NotPaired,
    /** Screen off, no Wi-Fi, or looking for the PC. */
    Waiting,
    Connecting,
    Synced,
    /** "Sync with phone" is off on the PC. */
    OffOnPc,
    /** The PC app is too old or too new for this one. */
    Mismatch,
    /** The history on this phone cannot be opened. */
    Locked,
}

/** A transfer of an item's content from the PC, while it runs or after it failed. */
data class Transfer(val done: Long, val total: Long, val failed: Boolean = false)

/** What this phone still has to be allowed, for background sync to work fully. */
data class ClipAccess(
    /** READ_LOGS, given once over adb. */
    val readLogsGranted: Boolean,
    /** Android's "allow access to device logs" box was accepted since the last start. */
    val logsFlowing: Boolean,
    /** "Appear on top". */
    val overlay: Boolean,
    /** Exempt from battery optimisation. */
    val batteryExempt: Boolean,
    /** Notifications, so the service's quiet notice and the resume notice can show. */
    val notifications: Boolean,
    /** Android has been asked for the log and has not answered. */
    val logChecking: Boolean = false,
    /** The last ask brought nothing. */
    val logRefused: Boolean = false,
    /** ...because it came within a minute of an earlier no. */
    val logTooSoon: Boolean = false,
    /** A window of the system came up after the last ask. */
    val logBoxSeen: Boolean = false,
    /** Android neither showed its question nor said no. */
    val logNoAnswer: Boolean = false,
    /** Waiting for a while now, and no box has come up. */
    val logQuiet: Boolean = false,
    /** The accessibility service is on, which needs no log at all. */
    val noticing: Boolean = false,
)

/** Each link between a copy in another app and the PC, for the "Copy check" in Settings. */
data class CopyCheck(
    /** Copies are noticed by the accessibility service, not by the log. */
    val noticing: Boolean = false,
    /** READ_LOGS. */
    val permission: Boolean = false,
    /** The process has the group that goes with it; `null` if it could not be seen. */
    val logGroup: Boolean? = null,
    val overlay: Boolean = false,
    val log: LogState = LogState(),
    /** When the small window last had the clipboard in reach. */
    val lastWindow: Long? = null,
    /** When a copy made on the phone last reached the PC. */
    val lastSent: Long? = null,
    /** ...and one that came the whole way: log line, small window, PC. */
    val lastWindowSent: Long? = null,
)
