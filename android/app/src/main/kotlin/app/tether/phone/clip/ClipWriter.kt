package app.tether.phone.clip

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.net.Uri
import android.os.PersistableBundle
import androidx.core.content.FileProvider
import java.io.File
import java.util.UUID

/**
 * Puts things on the phone's clipboard. Everything is marked as Tether's own, so that
 * capture never takes it for a copy made on the phone, and private things as sensitive.
 */
class ClipWriter(private val context: Context) {
    /** The only folder the FileProvider hands out (res/xml/clip_share_paths.xml). */
    private val shared = File(context.cacheDir, "clipshare")

    fun text(text: String, private: Boolean): ClipData = ClipData.newPlainText("Tether", text).also { mark(it, private) }

    /** A picture from the PC or the history, as a file other apps may read while it is the clip. */
    fun picture(png: ByteArray, id: String): Uri {
        val file = File(folder(id), "picture.png")
        file.writeBytes(png)
        return uriFor(file)
    }

    /** A copy of [source] that the FileProvider may hand out. */
    fun share(source: File, id: String): Uri {
        val copy = File(folder(id), source.name)
        source.copyTo(copy)
        return uriFor(copy)
    }

    fun uris(uris: List<Uri>, types: List<String>, private: Boolean): ClipData {
        val description = ClipDescription("Tether", types.distinct().toTypedArray())
        val clip = ClipData(description, ClipData.Item(uris.first()))
        uris.drop(1).forEach { clip.addItem(ClipData.Item(it)) }
        mark(clip, private)
        return clip
    }

    fun set(clip: ClipData): Boolean = runCatching {
        context.getSystemService(ClipboardManager::class.java).setPrimaryClip(clip)
    }.isSuccess

    /** Drop what an earlier clip shared. */
    fun clear() {
        shared.deleteRecursively()
    }

    /** Drop the plain copies of items that are gone. */
    fun keepOnly(wanted: (String) -> Boolean) {
        shared.listFiles().orEmpty().forEach { if (!wanted(it.name)) it.deleteRecursively() }
    }

    private fun folder(id: String) = File(File(shared, id), UUID.randomUUID().toString()).apply { mkdirs() }

    private fun uriFor(file: File) = FileProvider.getUriForFile(context, "${context.packageName}.clipshare", file)

    private fun mark(clip: ClipData, private: Boolean) {
        clip.description.extras = PersistableBundle().apply {
            putBoolean(OWN_MARKER, true)
            if (private) putBoolean(SENSITIVE_MARKER, true)
        }
    }
}
