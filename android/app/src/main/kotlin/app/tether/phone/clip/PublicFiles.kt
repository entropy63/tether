package app.tether.phone.clip

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.util.AtomicFile
import android.webkit.MimeTypeMap
import androidx.core.net.toUri
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.putJsonArray
import java.io.File
import java.io.InputStream

/** Where a transferred file went: how to open it, its path, and the name of its folder, both for showing. */
data class Moved(val uri: String, val path: String, val folder: String = TRANSFER_FOLDER)

/** One file that was saved. [instead]: the chosen folder did not take it, and it is in Download/Tether. */
data class Saved(val moved: Moved, val instead: Boolean)

enum class Whereabouts {
    Here,
    /** Moved or deleted by the person. */
    Gone,
    /** Its folder cannot be reached: a card that is out, or the permission is no longer held. */
    Unreachable,
}

/**
 * Downloads and Pictures, through MediaStore, which needs no storage permission for
 * the app's own files, and the folder the person chose, as documents. The history keeps
 * the path a file arrived at, so a small list in [remembered] says where each one is now.
 */
class PublicFiles(
    private val context: Context,
    private val remembered: File,
    private val folders: SaveFolders = SaveFolders(context),
) {
    private val file = AtomicFile(remembered)
    /** Addresses of documents that are being written. MediaStore looks after its own. */
    private val unfinished = File(remembered.path + ".unfinished")

    /** Move a finished file into the chosen folder, or else Download/Tether; `null` leaves it where it is. */
    fun save(source: File, where: SaveIn): Saved? {
        dropUnfinished()
        val ending = source.extension.lowercase()
        val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ending) ?: "application/octet-stream"
        val chosen = (where as? SaveIn.Folder)?.let { toFolder(source, type, it) }
        val moved = chosen ?: toDownloads(source, type, where as? SaveIn.Download ?: SaveIn.Tether) ?: return null
        if (!remember(source.path, moved)) {
            // Nothing would say where it went: it stays with the app, and is tried again.
            discard(moved.uri.toUri())
            return null
        }
        dropUnfinished()
        source.delete()
        return Saved(moved, instead = where is SaveIn.Folder && chosen == null)
    }

    private fun toDownloads(source: File, type: String, where: SaveIn): Moved? {
        val (uri, path) = store(
            MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY),
            where.name,
            source.name,
            type,
            source.length(),
        ) { source.inputStream() } ?: return null
        return Moved(uri.toString(), path, where.name)
    }

    /** Two files of one name are both kept: whoever holds the folder gives the second another name. */
    private fun toFolder(source: File, type: String, where: SaveIn.Folder): Moved? {
        var entry: Uri? = null
        return try {
            check(folders.reachable(where))
            val tree = where.tree.toUri()
            val uri = checkNotNull(
                DocumentsContract.createDocument(context.contentResolver, SaveFolders.root(tree), type, source.name),
            )
            entry = uri
            unfinished.appendText("$uri\n")
            val target = checkNotNull(context.contentResolver.openFileDescriptor(uri, "w"))
            ParcelFileDescriptor.AutoCloseOutputStream(target).use { out ->
                source.inputStream().use { it.copyTo(out) }
                // A card may be pulled out the moment the file is said to be there.
                out.fd.sync()
            }
            check(length(uri) == source.length())
            val name = folders.word(uri) ?: source.name
            Moved(uri.toString(), SaveFolders.pathOf(tree)?.let { "$it/$name" } ?: name, where.name)
        } catch (e: Exception) {
            entry?.let(::discard)
            null
        }
    }

    /** Delete a copy of ours that did not become a saved file. */
    private fun discard(uri: Uri) {
        if (document(uri)) {
            runCatching { DocumentsContract.deleteDocument(context.contentResolver, uri) }
            dropUnfinished()
        } else {
            runCatching { context.contentResolver.delete(uri, null, null) }
        }
    }

    /** Delete what was only half written, also when the app was closed meanwhile. */
    @Synchronized
    fun dropUnfinished() {
        if (!unfinished.exists()) return
        val finished = all().values.map { it.uri }.toSet()
        val left = unfinished.readLines().filter { line ->
            val uri = line.toUri()
            line.isNotEmpty() && line !in finished &&
                // One in a folder that is away is tried again later.
                runCatching { DocumentsContract.deleteDocument(context.contentResolver, uri) }.getOrDefault(false).not() &&
                !folders.answers(uri)
        }
        if (left.isEmpty()) unfinished.delete() else unfinished.writeText(left.joinToString("") { "$it\n" })
    }

    private fun length(uri: Uri) = context.contentResolver.openFileDescriptor(uri, "r")?.use { it.statSize }

    fun whereabouts(moved: Moved): Whereabouts {
        val uri = moved.uri.toUri()
        return when {
            readable(moved.uri) -> Whereabouts.Here
            document(uri) && !folders.answers(uri) -> Whereabouts.Unreachable
            else -> Whereabouts.Gone
        }
    }

    private fun document(uri: Uri) = uri.authority != MediaStore.AUTHORITY

    /** Whether what was moved there is still there: deleting it, or moving it away, ends the address. */
    fun readable(uri: String): Boolean = runCatching {
        val address = Uri.parse(uri)
        // A file in the bin can still be opened by its owner, but is gone for the person. Documents have no bin.
        val binned = !document(address) && context.contentResolver
            .query(address, arrayOf(MediaStore.MediaColumns.IS_TRASHED), null, null, null)
            ?.use { it.moveToFirst() && it.getInt(0) == 1 } == true
        !binned && context.contentResolver.openFileDescriptor(address, "r")?.use { true } == true
    }.getOrDefault(false)

    fun toPictures(png: ByteArray, name: String): Boolean = store(
        MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY),
        "${Environment.DIRECTORY_PICTURES}/Tether",
        name,
        "image/png",
        png.size.toLong(),
    ) { png.inputStream() } != null

    private fun store(
        collection: Uri,
        folder: String,
        name: String,
        type: String,
        length: Long,
        source: () -> InputStream,
    ): Pair<Uri, String>? {
        val resolver = context.contentResolver
        var entry: Uri? = null
        return try {
            val values = ContentValues().apply {
                put(MediaStore.MediaColumns.DISPLAY_NAME, name)
                put(MediaStore.MediaColumns.MIME_TYPE, type)
                put(MediaStore.MediaColumns.RELATIVE_PATH, folder)
                // Hidden from other apps until it is complete.
                put(MediaStore.MediaColumns.IS_PENDING, 1)
            }
            val uri = checkNotNull(resolver.insert(collection, values))
            entry = uri
            checkNotNull(resolver.openOutputStream(uri)).use { out -> source().use { it.copyTo(out) } }
            check(length(uri) == length)
            resolver.update(uri, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
            uri to (path(uri) ?: "/storage/emulated/0/$folder/$name")
        } catch (e: Exception) {
            entry?.let { runCatching { resolver.delete(it, null, null) } }
            null
        }
    }

    // DATA is only read, for a name to show; the file is always opened through its URI.
    @Suppress("DEPRECATION")
    private fun path(uri: Uri): String? = runCatching {
        context.contentResolver.query(uri, arrayOf(MediaStore.MediaColumns.DATA), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        }
    }.getOrNull()

    private fun all(): Map<String, Moved> = runCatching {
        Json.parseToJsonElement(file.readFully().decodeToString()).jsonObject.mapValues { (_, value) ->
            val pair = value.jsonArray
            // What an older Tether wrote has no folder: there was only the one.
            Moved(
                pair[0].jsonPrimitive.content, pair[1].jsonPrimitive.content,
                pair.getOrNull(2)?.jsonPrimitive?.content ?: TRANSFER_FOLDER,
            )
        }
    }.getOrDefault(emptyMap())

    @Synchronized
    fun lookUp(original: String): Moved? = all()[original]

    /** The folders that the files of each item are in. They arrived at `<item>/<name>`. */
    @Synchronized
    fun places(): Map<String?, Set<String>> =
        all().entries.groupBy({ File(it.key).parentFile?.name }, { it.value.folder }).mapValues { it.value.toSet() }

    /** Give back the permission for folders that no file of the history is in, except [now]. */
    @Synchronized
    fun releaseFolders(now: SaveIn) {
        val used = all().values.map { it.uri.toUri() }.filter(::document).map { SaveFolders.treeOf(it).toString() }
        folders.keepOnly(used.toSet() + setOfNotNull((now as? SaveIn.Folder)?.tree))
    }

    /** Forget where the files of items that are gone were moved to. */
    @Synchronized
    fun prune(used: Set<String>) {
        val known = all()
        if (known.keys.any { it !in used }) write(known.filterKeys { it in used }.toList())
    }

    /** `false`: it could not be written down. */
    @Synchronized
    private fun remember(original: String, moved: Moved): Boolean {
        runCatching { write((all() - original).toList().takeLast(MOST - 1) + (original to moved)) }
        // Android's AtomicFile does not say when it could not put the new list in place.
        return all()[original] == moved
    }

    private fun write(entries: List<Pair<String, Moved>>) {
        val json = buildJsonObject {
            entries.forEach { (from, to) ->
                putJsonArray(from) {
                    add(to.uri)
                    add(to.path)
                    add(to.folder)
                }
            }
        }
        remembered.parentFile?.mkdirs()
        val out = file.startWrite()
        try {
            out.write(json.toString().encodeToByteArray())
            file.finishWrite(out)
        } catch (e: java.io.IOException) {
            file.failWrite(out)
        }
    }

    private companion object {
        const val MOST = 2_000
    }
}
