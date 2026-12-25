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
)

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
)
