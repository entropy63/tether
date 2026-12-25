package app.tether.phone.clip

import android.app.DownloadManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract

/** What became of asking for a transferred file. */
enum class Opening {
    /** The phone's app for its type was started. */
    Opened,
    /** The folder is on the screen. */
    Folder,
    /** No app here opens it; nothing was started. */
    NoApp,
    /** An app file, which only a folder app may hand to Android's installer; nothing was started. */
    Installer,
    /** Moved or deleted since it arrived. */
    Missing,
    Failed,
}

/** Where transferred files go, as it is named to the person. */
const val TRANSFER_FOLDER = "Download/Tether"

const val APK_TYPE = "application/vnd.android.package-archive"

/** Hands a file to the phone's app for its type: a content address that app may read, never a path. */
fun viewIntent(uri: Uri, type: String): Intent = Intent(Intent.ACTION_VIEW)
    .setDataAndType(uri, type)
    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION)

/** The transfer folder itself where a files app takes that, the phone's Downloads list otherwise. */
fun folderIntents(): List<Intent> = listOf(
    Intent(Intent.ACTION_VIEW).setDataAndType(
        DocumentsContract.buildDocumentUri("com.android.externalstorage.documents", "primary:$TRANSFER_FOLDER"),
        DocumentsContract.Document.MIME_TYPE_DIR,
    ),
    Intent(DownloadManager.ACTION_VIEW_DOWNLOADS),
).map { it.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK) }

/** `false` if nothing on the phone takes it. */
fun Context.tryStart(intent: Intent): Boolean = try {
    startActivity(intent)
    true
} catch (_: ActivityNotFoundException) {
    false
} catch (_: SecurityException) {
    false
}
