package app.tether.phone.clip

import android.content.ContentResolver
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import app.tether.phone.link.DownloadLook
import java.io.InputStream

/** Something that was shared, or opened with Tether, and that the PC could download. */
sealed interface ForDownload {
    class Link(val link: String) : ForDownload {
        /** Short enough to be recognised; a magnet says nothing a person could read. */
        val shown: String
            get() = if (link.startsWith("magnet:", ignoreCase = true)) "A magnet link" else link.substringAfter("://").removeSuffix("/")
    }

    /** [name] can be empty. It is not read before the person has chosen. */
    class Torrent(val uri: Uri, val name: String) : ForDownload

    companion object {
        const val TORRENT_BYTES = 4 * 1024 * 1024
        private const val TORRENT_TYPE = "application/x-bittorrent"

        /**
         * One link or one torrent file, or `null` for everything else. [mayRead] is the same guard as for the
         * clipboard: only another app's `content:` address. [nameOf] asks that app, so this is not for the main thread.
         */
        fun of(intent: Intent, mayRead: (Uri) -> Boolean, nameOf: (Uri) -> String?): ForDownload? {
            if (intent.action == Intent.ACTION_VIEW) {
                val data = intent.data ?: return null
                if (data.scheme.equals("magnet", ignoreCase = true)) return DownloadLook.linkIn(data.toString())?.let(::Link)
                return torrent(data, intent.type, mayRead, nameOf)
            }
            if (intent.action != Intent.ACTION_SEND) return null
            val parts = Reading.parts(intent, mayRead) ?: return null
            // What is private stays what it is.
            if (parts.private) return null
            return when {
                parts.uris.size == 1 -> torrent(parts.uris.single(), intent.type, mayRead, nameOf)
                parts.uris.isEmpty() -> DownloadLook.linkIn(Reading.plain(parts.texts))?.let(::Link)
                else -> null
            }
        }

        private fun torrent(uri: Uri, type: String?, mayRead: (Uri) -> Boolean, nameOf: (Uri) -> String?): Torrent? {
            if (!mayRead(uri)) return null
            val name = nameOf(uri).orEmpty()
            return if (type == TORRENT_TYPE || name.endsWith(".torrent", ignoreCase = true)) Torrent(uri, name) else null
        }

        fun nameOf(from: ContentResolver, uri: Uri): String? = runCatching {
            from.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { row ->
                if (row.moveToFirst()) row.getString(0) else null
            }
        }.getOrNull()

        /** All of it, or one byte more than allowed: then it is too large. `null`: it cannot be read. */
        fun read(open: () -> InputStream?): ByteArray? =
            runCatching {
                open()?.use { from ->
                    // Android 12 has no readNBytes.
                    val into = ByteArray(TORRENT_BYTES + 1)
                    var size = 0
                    while (size < into.size) {
                        val got = from.read(into, size, into.size - size)
                        if (got < 0) break
                        size += got
                    }
                    into.copyOf(size)
                }
            }.getOrNull()

        /** The same thing as a share, for the clipboard: that is all it knows. */
        fun asShare(what: ForDownload, original: Intent): Intent = when {
            original.action != Intent.ACTION_VIEW -> original
            what is Link -> Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, what.link)
            what is Torrent -> Intent(Intent.ACTION_SEND).setType(TORRENT_TYPE).putExtra(Intent.EXTRA_STREAM, what.uri)
            else -> original
        }

        /** Tether was chosen to open something and there are no downloads: as a share too. */
        fun opened(intent: Intent): Intent {
            if (intent.action != Intent.ACTION_VIEW) return intent
            val data = intent.data ?: return intent
            return if (data.scheme.equals("magnet", ignoreCase = true)) asShare(Link(data.toString()), intent)
            else asShare(Torrent(data, ""), intent)
        }
    }
}
