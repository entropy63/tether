package app.tether.phone.clip

import android.content.ClipData
import android.content.ClipDescription
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.content.res.AssetFileDescriptor
import android.net.Uri
import android.provider.OpenableColumns
import android.text.Html
import android.webkit.MimeTypeMap
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.InputStream

/** What was found on the clipboard or in a share, not yet read. */
class Parts(
    val texts: List<Text>,
    val uris: List<Uri>,
    val private: Boolean,
) {
    class Text(val plain: CharSequence?, val html: String?)

    override fun toString() = "Parts"
}

/** The content of [Parts], opened while the app may still read it. */
sealed interface Opened {
    val private: Boolean

    class Text(val texts: List<Parts.Text>, override val private: Boolean) : Opened
    class Image(val bytes: ByteArray, val name: String?, override val private: Boolean) : Opened
    class Files(val sources: List<Source>, val key: String, override val private: Boolean) : Opened
    class Failed(val tooBig: Boolean, override val private: Boolean = false) : Opened
}

enum class Kept { Added, TooBig, Failed }

/** The URIs of a clip that may be read, and the rest as text. */
object Reading {
    /**
     * Only `content:` URIs of other apps are opened. A `file:` URI, or one of this
     * app's own providers, could point anywhere in this app's private files.
     */
    fun mayRead(uri: Uri, ownPackage: String, providerPackage: (String) -> String?): Boolean {
        if (uri.scheme != ContentResolver.SCHEME_CONTENT) return false
        val authority = uri.authority?.substringAfterLast('@')?.takeIf { it.isNotEmpty() } ?: return false
        if (authority == ownPackage || authority.startsWith("$ownPackage.")) return false
        return providerPackage(authority) != ownPackage
    }

    fun isOwn(description: ClipDescription?) = description?.extras?.getBoolean(OWN_MARKER) == true

    fun isPrivate(description: ClipDescription?) = description?.extras?.getBoolean(SENSITIVE_MARKER) == true

    /** `null` when there is nothing to keep, or it is Tether's own. */
    fun parts(clip: ClipData?, mayRead: (Uri) -> Boolean): Parts? {
        if (clip == null || isOwn(clip.description)) return null
        val texts = mutableListOf<Parts.Text>()
        val uris = mutableListOf<Uri>()
        for (i in 0 until clip.itemCount) {
            val item = clip.getItemAt(i)
            val uri = item.uri
            if (uri != null && mayRead(uri) && uris.size <= CaptureLimits.FILES) uris += uri
            val plain = item.text?.takeIf { it.isNotEmpty() }
            val html = item.htmlText?.takeIf { it.isNotEmpty() }
            // A web address may travel as a URI alone. A file or content address is not text.
            val link = uri?.takeIf { plain == null && html == null && it.scheme in LINKS }?.toString()
            if (plain != null || html != null || link != null) texts += Parts.Text(plain ?: link, html)
        }
        if (texts.isEmpty() && uris.isEmpty()) return null
        return Parts(texts, uris, isPrivate(clip.description))
    }

    fun parts(share: Intent, mayRead: (Uri) -> Boolean): Parts? {
        if (share.action != Intent.ACTION_SEND && share.action != Intent.ACTION_SEND_MULTIPLE) return null
        val many = share.action == Intent.ACTION_SEND_MULTIPLE
        @Suppress("DEPRECATION")
        val uris = runCatching {
            if (many) {
                share.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM).orEmpty()
            } else {
                listOfNotNull(share.getParcelableExtra<Uri>(Intent.EXTRA_STREAM))
            }
        }.getOrDefault(emptyList()).filterNotNull().filter(mayRead).take(CaptureLimits.FILES + 1)
        val texts = if (many) {
            share.getCharSequenceArrayListExtra(Intent.EXTRA_TEXT).orEmpty()
        } else {
            listOfNotNull(share.getCharSequenceExtra(Intent.EXTRA_TEXT))
        }.filter { !it.isNullOrEmpty() }.map { Parts.Text(it, null) }
        if (texts.isEmpty() && uris.isEmpty()) return null
        return Parts(texts, uris, isPrivate(share.clipData?.description))
    }

    fun plain(texts: List<Parts.Text>): String = texts.mapNotNull { text ->
        text.plain?.toString()
            ?: text.html?.let { Html.fromHtml(it, Html.FROM_HTML_MODE_COMPACT).toString().trim() }
    }.filter { it.isNotEmpty() }.joinToString("\n")

    private val LINKS = setOf("http", "https", "mailto", "tel", "geo")
}

/** Reads what [Reading] found and puts it into the history. Blocks: never on the main thread. */
class Intake(private val context: Context, private val store: ClipStore, private val files: CopiedFiles) {
    /** The last files kept, so that the same ones again do not become a second item. */
    private var lastFiles: Pair<String, List<String>>? = null

    fun mayRead(uri: Uri): Boolean = Reading.mayRead(uri, context.packageName) { authority ->
        context.packageManager.resolveContentProvider(authority, 0)?.packageName
    }

    /**
     * Read or open everything that needs the permission to read, which may end with the
     * window that has the clipboard. A picture is read whole, files are only opened.
     */
    fun open(parts: Parts): Opened {
        if (parts.uris.isEmpty()) return Opened.Text(parts.texts, parts.private)
        val resolver = context.contentResolver
        return try {
            if (parts.uris.size > CaptureLimits.FILES) return Opened.Failed(tooBig = true)
            val only = parts.uris.singleOrNull()
            if (only != null && resolver.getType(only)?.startsWith("image/") == true) {
                val bytes = resolver.openInputStream(only)?.use(::picture)
                if (bytes != null) return Opened.Image(bytes, name(only), parts.private)
            }
            val opened = mutableListOf<AssetFileDescriptor>()
            try {
                val sources = parts.uris.map { uri ->
                    val file = checkNotNull(resolver.openAssetFileDescriptor(uri, "r"))
                    opened += file
                    Source(name(uri), release = { runCatching { file.close() } }) { file.createInputStream() }
                }
                // A cache address may be used again for new content: the size is part of it.
                val key = parts.uris.zip(opened).joinToString("\n") { (uri, file) -> "$uri ${file.length}" }
                Opened.Files(sources, key, parts.private)
            } catch (e: Exception) {
                opened.forEach { runCatching { it.close() } }
                throw e
            }
        } catch (e: Exception) {
            // The other app's provider failed: keep the text that came with it, if any.
            if (parts.texts.isEmpty()) Opened.Failed(tooBig = false) else Opened.Text(parts.texts, parts.private)
        } catch (e: OutOfMemoryError) {
            Opened.Failed(tooBig = true)
        }
    }

    /** The whole of a picture, or `null` when it is too big to be handled as one. */
    private fun picture(input: InputStream): ByteArray? {
        val out = ByteArrayOutputStream()
        val buffer = ByteArray(64 * 1024)
        while (true) {
            val read = input.read(buffer)
            if (read < 0) return out.toByteArray()
            if (out.size() + read > CaptureLimits.IMAGE_SOURCE_BYTES) return null
            out.write(buffer, 0, read)
        }
    }

    private fun name(uri: Uri): String? {
        val shown = runCatching {
            context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                if (it.moveToFirst()) it.getString(0) else null
            }
        }.getOrNull()
        val name = shown?.takeIf { it.isNotBlank() } ?: uri.lastPathSegment?.substringAfterLast('/')
        if (name != null && '.' in name) return name
        val ending = runCatching { context.contentResolver.getType(uri) }.getOrNull()
            ?.let { MimeTypeMap.getSingleton().getExtensionFromMimeType(it) }
        return if (ending == null) name else "${name ?: "file"}.$ending"
    }

    /** [at] is when the copy was made, 0 for just now. */
    /** [asked]: the person sent it on purpose, so a picture does not wait for Wi-Fi. */
    fun keep(opened: Opened, at: Long = 0, asked: Boolean = false): Kept = when (opened) {
        is Opened.Text -> text(opened, at)
        is Opened.Image -> {
            val picture = Images.prepare(opened.bytes)
            if (picture != null) {
                val added = store.addImage(picture.png, picture.thumb, opened.private, at)
                if (asked && added is Reply.Ok) store.sendNow(added.value)
                kept(added)
            } else {
                // Not a picture after all (or not one Android reads): keep the file.
                files(listOf(Source(opened.name) { ByteArrayInputStream(opened.bytes) }), null, opened.private, at)
            }
        }
        is Opened.Files -> files(opened.sources, opened.key, opened.private, at)
        is Opened.Failed -> if (opened.tooBig) Kept.TooBig else Kept.Failed
    }

    private fun text(opened: Opened.Text, at: Long): Kept {
        val text = Reading.plain(opened.texts)
        return when {
            text.isEmpty() -> Kept.Failed
            text.length > CaptureLimits.TEXT_BYTES || text.encodeToByteArray().size > CaptureLimits.TEXT_BYTES ->
                Kept.TooBig
            else -> kept(store.addText(text, opened.private, at))
        }
    }

    @Synchronized
    private fun files(sources: List<Source>, key: String?, private: Boolean, at: Long): Kept {
        try {
            val last = lastFiles?.takeIf { (same, paths) -> same == key && paths.all { java.io.File(it).isFile } }
            val (paths, bytes) = if (last != null) {
                last.second to last.second.sumOf { java.io.File(it).length() }
            } else {
                files.save(sources)
            }
            val answer = store.addFiles(paths, bytes, private, at)
            if (answer is Reply.Ok && key != null) lastFiles = key to paths
            return kept(answer)
        } catch (e: TooBig) {
            return Kept.TooBig
        } catch (e: Exception) {
            return Kept.Failed
        } finally {
            sources.forEach { it.release() }
        }
    }

    private fun kept(answer: Reply<String>): Kept = when {
        answer is Reply.Ok -> Kept.Added
        answer is Reply.Failed && answer.code == "too_big" -> Kept.TooBig
        else -> Kept.Failed
    }
}

/**
 * Which clip has been taken already. Reading the same one again (the app is opened,
 * a second log line comes) must not move it to the top of the history, and from
 * there onto the PC's clipboard.
 */
class Seen(private val load: () -> Long, private val save: (Long) -> Unit) {
    /** What was in the last clip, kept in memory only. */
    private var last: Int? = null

    /**
     * `true` the first time this clip is met. Android stamps each clip with when it
     * was set, which is all that is remembered across restarts.
     */
    @Synchronized
    fun take(clip: ClipData): Boolean {
        val stamp = clip.description.timestamp
        val mark = (0 until clip.itemCount).map { clip.getItemAt(it).run { "$text $htmlText $uri" } }.hashCode()
        val same = if (stamp == 0L) {
            mark == last
        } else {
            stamp == load() && (last == null || mark == last)
        }
        if (same) return false
        last = mark
        save(stamp)
        return true
    }

    /** The clip could not be read after all: take it again next time. */
    @Synchronized
    fun forget() {
        last = null
        save(0)
    }
}
