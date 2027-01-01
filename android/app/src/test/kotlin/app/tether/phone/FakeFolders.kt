package app.tether.phone

import android.Manifest
import android.content.Intent
import android.content.pm.ProviderInfo
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.provider.DocumentsProvider
import app.tether.phone.clip.STORAGE
import org.robolectric.Robolectric
import org.robolectric.RuntimeEnvironment
import java.io.File
import java.io.FileNotFoundException

/**
 * A phone's storage as Android's own provider shows it, over real files: a document is
 * `<volume>:<path>`, and a second one of the same name becomes "name (1).ext".
 */
class FakeFolders : DocumentsProvider() {
    /** Volumes that are in the phone, and where they are on this machine. */
    val volumes = mutableMapOf<String, File>()
    /** As if there were no room left: a file can be made, and nothing written into it. */
    var full = false
    /** As if the end of a file never reached the card. */
    var short = false
    var readOnly = false

    override fun onCreate() = true

    fun file(id: String): File {
        val root = volumes[id.substringBefore(':')] ?: throw FileNotFoundException(id)
        return File(root, id.substringAfter(':'))
    }

    private fun there(id: String) = file(id).also { if (!it.exists()) throw FileNotFoundException(id) }

    override fun queryRoots(projection: Array<String>?): Cursor = MatrixCursor(arrayOf("root_id"))

    override fun queryDocument(id: String, projection: Array<String>?): Cursor {
        val file = there(id)
        val columns = projection ?: arrayOf(Document.COLUMN_DOCUMENT_ID)
        return MatrixCursor(columns).apply {
            addRow(
                columns.map {
                    when (it) {
                        Document.COLUMN_DOCUMENT_ID -> id
                        Document.COLUMN_DISPLAY_NAME -> file.name
                        Document.COLUMN_SIZE -> file.length()
                        Document.COLUMN_MIME_TYPE -> if (file.isDirectory) Document.MIME_TYPE_DIR else "application/octet-stream"
                        Document.COLUMN_FLAGS -> if (file.isDirectory && !readOnly) Document.FLAG_DIR_SUPPORTS_CREATE else 0
                        // As Android's own do with a column that is not theirs.
                        else -> throw IllegalArgumentException(it)
                    }
                },
            )
        }
    }

    override fun queryChildDocuments(parent: String, projection: Array<String>?, order: String?): Cursor =
        MatrixCursor(projection ?: arrayOf(Document.COLUMN_DOCUMENT_ID))

    override fun isChildDocument(parent: String, id: String) = id == parent || id.startsWith("$parent/") || id.startsWith(parent)

    override fun getDocumentType(id: String): String =
        if (there(id).isDirectory) Document.MIME_TYPE_DIR else "application/octet-stream"

    override fun createDocument(parent: String, type: String, name: String): String {
        var file = File(there(parent), name)
        var n = 0
        while (!file.createNewFile()) {
            n++
            val ending = name.substringAfterLast('.', "").let { if (it.isEmpty()) "" else ".$it" }
            file = File(there(parent), name.removeSuffix(ending) + " ($n)" + ending)
        }
        return "$parent/${file.name}"
    }

    override fun deleteDocument(id: String) {
        there(id).delete()
    }

    override fun openDocument(id: String, mode: String, signal: CancellationSignal?): ParcelFileDescriptor {
        val file = there(id)
        if (short && mode == "r") {
            val cut = File.createTempFile("cut", null).apply { writeBytes(file.readBytes().dropLast(1).toByteArray()) }
            return ParcelFileDescriptor.open(cut, ParcelFileDescriptor.MODE_READ_ONLY)
        }
        if (full && mode != "r") return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.parseMode(mode))
    }

    companion object {
        fun install(vararg volumes: Pair<String, File>, authority: String = STORAGE): FakeFolders {
            val info = ProviderInfo().apply {
                this.authority = authority
                exported = true
                grantUriPermissions = true
                readPermission = Manifest.permission.MANAGE_DOCUMENTS
                writePermission = Manifest.permission.MANAGE_DOCUMENTS
                name = FakeFolders::class.java.name
                packageName = "test.folders"
                applicationInfo = RuntimeEnvironment.getApplication().applicationInfo
            }
            return Robolectric.buildContentProvider(FakeFolders::class.java).create(info).get()
                .also { it.volumes += volumes }
        }

        /** What Android's chooser gives for a folder. */
        fun tree(id: String, authority: String = STORAGE): Uri = DocumentsContract.buildTreeDocumentUri(authority, id)

        /** The person, or Android, takes the permission back. */
        fun takeBack(tree: Uri) = RuntimeEnvironment.getApplication().contentResolver.releasePersistableUriPermission(
            tree, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
        )

    }
}
