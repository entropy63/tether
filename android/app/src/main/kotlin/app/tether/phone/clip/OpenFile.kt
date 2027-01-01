package app.tether.phone.clip

import android.app.DownloadManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.MediaStore
import androidx.core.net.toUri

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
    /** In a folder that cannot be reached now. */
    Unreachable,
    Failed,
}

/** Where transferred files go until another folder is chosen, as it is named to the person. */
const val TRANSFER_FOLDER = "Download/Tether"

const val APK_TYPE = "application/vnd.android.package-archive"

/** Hands a file to the phone's app for its type: a content address that app may read, never a path. */
fun viewIntent(uri: Uri, type: String): Intent = Intent(Intent.ACTION_VIEW)
    .setDataAndType(uri, type)
    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION)

/** Samsung's file manager, "My Files". */
const val SAMSUNG_FILES = "com.sec.android.app.myfiles"

/**
 * The folder of a transferred file, tried in this order: Samsung's My Files, started in it; the
 * system Files app, where it takes a folder; for Download the phone's Downloads list. Only the
 * first is told where to go by path, and Android has no way to ask any of them to mark one file.
 *
 * My Files has no published way in: the action and the extra are the ones other apps use.
 */
fun folderIntents(
    moved: Moved? = null,
    root: String = Environment.getExternalStorageDirectory().absolutePath,
): List<Intent> {
    val tree = moved?.uri?.toUri()?.takeIf { it.authority != MediaStore.AUTHORITY }?.let(SaveFolders::treeOf)
    val download = moved?.folder ?: TRANSFER_FOLDER
    val path = if (tree == null) "$root/$download" else SaveFolders.pathOf(tree, root)
    val document = when {
        tree == null -> DocumentsContract.buildDocumentUri(STORAGE, "primary:$download")
        tree.authority == STORAGE -> DocumentsContract.buildDocumentUri(STORAGE, DocumentsContract.getTreeDocumentId(tree))
        else -> SaveFolders.root(tree)
    }
    return listOfNotNull(
        path?.let {
            Intent("samsung.myfiles.intent.action.LAUNCH_MY_FILES")
                .setPackage(SAMSUNG_FILES)
                .putExtra("samsung.myfiles.intent.extra.START_PATH", it)
        },
        Intent(Intent.ACTION_VIEW).setDataAndType(document, DocumentsContract.Document.MIME_TYPE_DIR),
        Intent(DownloadManager.ACTION_VIEW_DOWNLOADS).takeIf { tree == null },
    ).map { it.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK) }
}

/** `false` if nothing on the phone takes it. */
fun Context.tryStart(intent: Intent): Boolean = try {
    startActivity(intent)
    true
} catch (_: ActivityNotFoundException) {
    false
} catch (_: SecurityException) {
    false
}
