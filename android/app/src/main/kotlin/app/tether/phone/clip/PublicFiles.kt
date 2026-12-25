package app.tether.phone.clip

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore
import android.util.AtomicFile
import android.webkit.MimeTypeMap
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.putJsonArray
import java.io.File
import java.io.InputStream

/** Where a transferred file went: how to open it, and its path for showing. */
data class Moved(val uri: String, val path: String)

/**
 * Downloads and Pictures, through MediaStore, which needs no storage permission for
 * the app's own files. The history keeps the path a file arrived at, so a small list
 * in [remembered] says where each one is now.
 */
class PublicFiles(private val context: Context, private val remembered: File) {
    private val file = AtomicFile(remembered)

    /** Move a finished file into Download/Tether; `false` leaves it where it is. */
    fun toDownloads(source: File): Boolean {
        val ending = source.extension.lowercase()
        val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ending) ?: "application/octet-stream"
        val (uri, path) = store(
            MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY),
            "${Environment.DIRECTORY_DOWNLOADS}/Tether",
            source.name,
            type,
        ) { source.inputStream() } ?: return false
        remember(source.path, Moved(uri.toString(), path))
        source.delete()
        return true
    }

    /** Whether what was moved there is still there: deleting it, or moving it away, ends the address. */
    fun readable(uri: String): Boolean = runCatching {
        val address = Uri.parse(uri)
        // A file in the bin can still be opened by its owner, but is gone for the person.
        val binned = context.contentResolver
            .query(address, arrayOf(MediaStore.MediaColumns.IS_TRASHED), null, null, null)
            ?.use { it.moveToFirst() && it.getInt(0) == 1 } == true
        !binned && context.contentResolver.openFileDescriptor(address, "r")?.use { true } == true
    }.getOrDefault(false)

    fun toPictures(png: ByteArray, name: String): Boolean = store(
        MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY),
        "${Environment.DIRECTORY_PICTURES}/Tether",
        name,
        "image/png",
    ) { png.inputStream() } != null

    private fun store(
        collection: Uri,
        folder: String,
        name: String,
        type: String,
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
            Moved(pair[0].jsonPrimitive.content, pair[1].jsonPrimitive.content)
        }
    }.getOrDefault(emptyMap())

    @Synchronized
    fun lookUp(original: String): Moved? = all()[original]

    /** Forget where the files of items that are gone were moved to. */
    @Synchronized
    fun prune(used: Set<String>) {
        val known = all()
        if (known.keys.any { it !in used }) write(known.filterKeys { it in used }.toList())
    }

    @Synchronized
    private fun remember(original: String, moved: Moved) =
        write((all() - original).toList().takeLast(MOST - 1) + (original to moved))

    private fun write(entries: List<Pair<String, Moved>>) {
        val json = buildJsonObject {
            entries.forEach { (from, to) ->
                putJsonArray(from) {
                    add(to.uri)
                    add(to.path)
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
