package app.tether.phone.clip

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Environment
import android.os.storage.StorageManager
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import androidx.core.net.toUri

/** Where the files that the PC sends are saved: one folder for all of them, chosen in Settings. */
sealed interface SaveIn {
    /** As it is named to the person. */
    val name: String

    data object Tether : SaveIn {
        override val name get() = TRANSFER_FOLDER
    }

    /** Android's folder chooser does not hand out Download itself. */
    data object Download : SaveIn {
        override val name get() = DOWNLOAD
    }

    /** One from Android's folder chooser, by the address it gave. */
    data class Folder(val tree: String, override val name: String) : SaveIn {
        override fun toString() = "Folder"
    }
}

private const val DOWNLOAD = "Download"

/** The phone's own storage and its cards, as documents. */
internal const val STORAGE = "com.android.externalstorage.documents"

/**
 * The folders from Android's chooser, and the permissions for them. A file in one can be opened
 * only while the permission for its folder is held, so an earlier folder's stays as long as the
 * history has a file there.
 */
class SaveFolders(private val context: Context) {
    private val resolver get() = context.contentResolver

    /**
     * Keep what the chooser gave; `null` if nothing can be saved there. Android lets an app hold
     * only so many: the oldest make room, but never the one of [now].
     */
    fun take(tree: Uri, now: SaveIn): SaveIn? = runCatching {
        if (tree.authority == STORAGE) {
            when (DocumentsContract.getTreeDocumentId(tree)) {
                "primary:$DOWNLOAD" -> return SaveIn.Download
                "primary:$TRANSFER_FOLDER" -> return SaveIn.Tether
            }
        }
        val held = held()
        if (tree !in held) {
            held.filter { it.toString() != (now as? SaveIn.Folder)?.tree }.take(maxOf(0, held.size - MOST + 1)).forEach(::release)
        }
        resolver.takePersistableUriPermission(tree, READ_AND_WRITE)
        val folder = SaveIn.Folder(tree.toString(), name(tree))
        if (reachable(folder)) return folder
        if (tree !in held) release(tree)
        null
    }.getOrNull()

    /** Whether a file can be saved there now. Download always takes one, if there is room. */
    fun reachable(where: SaveIn): Boolean {
        if (where !is SaveIn.Folder) return true
        val tree = where.tree.toUri()
        return resolver.persistedUriPermissions.any { it.uri == tree && it.isReadPermission && it.isWritePermission } &&
            flags(tree)?.let { it and Document.FLAG_DIR_SUPPORTS_CREATE != 0 } == true
    }

    /** Whether the folder of a saved file answers: if it does, a file that is not there is gone. */
    fun answers(file: Uri): Boolean = runCatching {
        val tree = treeOf(file)
        tree in held() && flags(tree) != null
    }.getOrDefault(false)

    /** Give back the permission for every folder but those in [wanted]. */
    fun keepOnly(wanted: Set<String>) = held().filter { it.toString() !in wanted }.forEach(::release)

    /** By age, the oldest first. */
    fun held(): List<Uri> = resolver.persistedUriPermissions.sortedBy { it.persistedTime }.map { it.uri }

    private fun release(tree: Uri) {
        runCatching { resolver.releasePersistableUriPermission(tree, READ_AND_WRITE) }
    }

    /** What can be done in the folder; `null` if it is not there. */
    private fun flags(tree: Uri): Int? = runCatching {
        resolver.query(root(tree), arrayOf(Document.COLUMN_MIME_TYPE, Document.COLUMN_FLAGS), null, null)?.use {
            if (it.moveToFirst() && it.getString(0) == Document.MIME_TYPE_DIR) it.getInt(1) else null
        }
    }.getOrNull()

    private fun name(tree: Uri): String {
        val id = DocumentsContract.getTreeDocumentId(tree)
        if (tree.authority != STORAGE) return word(root(tree)) ?: id.substringAfterLast('/').substringAfterLast(':')
        val path = id.substringAfter(':')
        val start = when (val volume = id.substringBefore(':')) {
            PRIMARY -> if (path.isEmpty()) "Internal storage" else ""
            HOME -> Environment.DIRECTORY_DOCUMENTS
            else -> context.getSystemService(StorageManager::class.java).storageVolumes
                .firstOrNull { it.uuid.equals(volume, ignoreCase = true) }?.getDescription(context) ?: "SD card"
        }
        return listOf(start, path).filter { it.isNotEmpty() }.joinToString("/")
    }

    /** What the folder's own app calls a document. */
    fun word(document: Uri): String? = runCatching {
        resolver.query(document, arrayOf(Document.COLUMN_DISPLAY_NAME), null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        }
    }.getOrNull()

    companion object {
        private const val PRIMARY = "primary"
        private const val HOME = "home"
        private const val READ_AND_WRITE = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION

        /** Far below Android's own limit, which drops the oldest by itself. */
        const val MOST = 100

        /** The folder itself, as a document. */
        fun root(tree: Uri): Uri =
            DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))

        /** The folder that a file's address belongs to. */
        fun treeOf(file: Uri): Uri =
            DocumentsContract.buildTreeDocumentUri(file.authority, DocumentsContract.getTreeDocumentId(file))

        /** Its path, if it is a folder of the phone's storage or a card. [primary] is the phone's own. */
        fun pathOf(tree: Uri, primary: String = Environment.getExternalStorageDirectory().absolutePath): String? {
            if (tree.authority != STORAGE) return null
            val id = DocumentsContract.getTreeDocumentId(tree)
            val start = when (val volume = id.substringBefore(':')) {
                PRIMARY -> primary
                HOME -> "$primary/${Environment.DIRECTORY_DOCUMENTS}"
                else -> "/storage/$volume"
            }
            return listOf(start, id.substringAfter(':')).filter { it.isNotEmpty() }.joinToString("/")
        }
    }
}
