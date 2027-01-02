package app.tether.phone.clip

import android.util.AtomicFile
import app.tether.phone.core.Native
import app.tether.phone.link.Link
import app.tether.phone.data.SecretBox
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.add
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import java.io.File
import java.security.SecureRandom
import java.util.concurrent.ConcurrentHashMap

/** The calls of the shared core that the clipboard uses, so that tests can stand in for it. */
interface ClipNative {
    fun open(identity: ByteArray, record: String): String
    fun close(handle: Long)
    fun clipOpen(dir: String, key: ByteArray, stateFile: String): String
    fun clipCall(request: String): String
    fun clipAddImage(png: ByteArray, thumb: ByteArray, private: Boolean, at: Long): String
    fun clipImage(id: String): ByteArray
    fun clipThumb(id: String): ByteArray
}

open class CoreClipNative : ClipNative {
    override fun open(identity: ByteArray, record: String) = Native.open(identity, record, true, false, "")
    // One may be blocked in a wait for the PC's news: it ends with this, and not a minute later.
    override fun close(handle: Long) = Native.cut(handle)
    override fun clipOpen(dir: String, key: ByteArray, stateFile: String) = Native.clipOpen(dir, key, stateFile)
    override fun clipCall(request: String) = Native.clipCall(request)
    override fun clipAddImage(png: ByteArray, thumb: ByteArray, private: Boolean, at: Long) =
        Native.clipAddImage(png, thumb, private, at)
    override fun clipImage(id: String) = Native.clipImage(id)
    override fun clipThumb(id: String) = Native.clipThumb(id)
}

object RealClipNative : CoreClipNative()

/** The core, with connections made through [link], which picks the way to the PC. */
class DialledClipNative(private val link: Link) : CoreClipNative() {
    override fun open(identity: ByteArray, record: String) = link.open(identity, record)
}

/** An answer of the core. */
sealed interface Reply<out T> {
    data class Ok<T>(val value: T) : Reply<T>
    data class Failed(val code: String) : Reply<Nothing>
}

val <T> Reply<T>.value: T? get() = (this as? Reply.Ok)?.value

/** When the history from before the update was set aside, and when it took the place of the other. */
data class KeptClips(val before: Long? = null, val after: Long? = null)
data class Synced(val changed: Int, val newest: String?)
/** [offered]: files the person at the PC has just sent to this phone. */
data class News(val changes: Boolean, val wanted: List<String>, val offered: List<String> = emptyList())
data class Connected(val handle: Long, val record: String)

/** How far a transfer is: `state` is going, done, cancelled or gone. */
data class Step(val state: String, val done: Long = 0, val total: Long = 0)

/** An item on a connection for files; `state` may also be failed. [note]: a line for the log, when done. */
data class Carried(val id: String, val step: Step, val note: String? = null)

/**
 * The history and sync in the shared core. The history's key is 32 random bytes,
 * kept only as sealed by the Android Keystore. Every call blocks: never on the main thread.
 */
class ClipStore(
    private val folder: File,
    private val box: SecretBox,
    private val native: ClipNative,
    /** Other devices show another picture for a copy from a tablet. */
    private val tablet: Boolean = false,
    private val sharing: () -> Boolean,
) {
    private val keyFile = AtomicFile(File(folder, "key"))
    private val history = File(folder, "history")

    @Volatile var isOpen = false
        private set

    /**
     * `false` when the history cannot be opened. It is never deleted or replaced:
     * a later try may succeed.
     */
    @Synchronized
    fun ensureOpen(): Boolean {
        if (isOpen) return true
        val opened = runCatching {
            folder.mkdirs()
            val key = key() ?: return false
            try {
                answer(native.clipOpen(history.path, key, File(folder, "sync.json").path)) { }
            } finally {
                key.fill(0)
            }
        }.getOrNull() // The library or the Keystore is not there.
        isOpen = opened is Reply.Ok
        if (isOpen) {
            setSharing(sharing())
            done("here") { put("tablet", tablet) }
        }
        return isOpen
    }

    private fun key(): ByteArray? {
        if (keyFile.baseFile.exists()) {
            return box.open(keyFile.readFully())?.takeIf { it.size == KEY_BYTES }
        }
        // A history without its key stays as it is; a new key could not open it.
        if (File(history, "log.bin").exists()) return null
        val key = ByteArray(KEY_BYTES).also(SecureRandom()::nextBytes)
        val sealed = box.seal(key)
        val out = keyFile.startWrite()
        try {
            out.write(sealed)
            keyFile.finishWrite(out)
        } catch (e: java.io.IOException) {
            keyFile.failWrite(out)
            throw e
        }
        return key
    }

    private fun <T> answer(json: String, read: (JsonElement) -> T): Reply<T> = runCatching {
        val answer = Json.parseToJsonElement(json).jsonObject
        val error = answer["error"]
        if (error != null) Reply.Failed(error.jsonPrimitive.content) else Reply.Ok(read(answer.getValue("ok")))
    }.getOrElse { Reply.Failed("invalid") }

    private fun <T> call(op: String, read: (JsonElement) -> T, fields: JsonObjectBuilder.() -> Unit = {}): Reply<T> {
        val request = buildJsonObject {
            put("op", op)
            fields()
        }
        return answer(native.clipCall(request.toString()), read)
    }

    private fun done(op: String, fields: JsonObjectBuilder.() -> Unit = {}) = call(op, { }, fields) is Reply.Ok

    fun setSharing(on: Boolean) {
        done("sharing") { put("on", on) }
    }

    /** `null`: not added (too long, or the history could not be written). */
    /** [at] is when the copy was made, in milliseconds since 1970; 0 is now. */
    fun addText(text: String, private: Boolean, at: Long = 0): Reply<String> = call("add_text", ::addedId) {
        put("text", text)
        put("private", private)
        put("at", at.coerceAtLeast(0))
    }

    fun addImage(png: ByteArray, thumb: ByteArray, private: Boolean, at: Long = 0): Reply<String> =
        answer(native.clipAddImage(png, thumb, private, at.coerceAtLeast(0)), ::addedId)

    fun addFiles(paths: List<String>, bytes: Long, private: Boolean, at: Long = 0): Reply<String> =
        call("add_files", ::addedId) {
            putJsonArray("paths") { paths.forEach { add(it) } }
            put("bytes", bytes)
            put("private", private)
            put("at", at.coerceAtLeast(0))
    }

    private fun addedId(ok: JsonElement) = ok.jsonObject.getValue("id").jsonPrimitive.content

    fun list(tab: ClipTab, query: String, limit: Int): ClipPage = rows(tab, query, limit) ?: ClipPage(emptyList(), 0)

    /** The core hands out at most [PAGE] rows at a time; `null` when it would not. */
    private fun rows(tab: ClipTab, query: String, limit: Int): ClipPage? {
        val items = mutableListOf<ClipItem>()
        var total = 0
        do {
            val page = call("list", ::page) {
                put("tab", tab.wire)
                put("query", query)
                put("offset", items.size)
                put("limit", minOf(PAGE, limit - items.size))
            }.value ?: return null
            total = page.total
            items += page.items
        } while (page.items.isNotEmpty() && items.size < minOf(limit, total))
        return ClipPage(items, total)
    }

    private fun page(ok: JsonElement) = ClipPage(
        (ok.jsonObject.getValue("items") as JsonArray).map { item(it.jsonObject) },
        ok.jsonObject.getValue("total").jsonPrimitive.int,
    )

    /** The first rows, as the round of sync that runs found them; `null` when none runs. Does not wait. */
    fun meanwhile(tab: ClipTab): ClipPage? =
        call("meanwhile", { ok -> if (ok is JsonNull) null else page(ok) }) { put("tab", tab.wire) }.value

    /** Every path the history points to, or `null` when that cannot be told for certain. */
    fun usedPaths(): Set<String>? {
        if (!isOpen) return null
        val used = mutableSetOf<String>()
        ClipTab.entries.forEach { tab ->
            val all = rows(tab, "", Int.MAX_VALUE) ?: return null
            if (all.items.size < all.total) return null
            all.items.filter { !it.away && it.fileCount > 0 }.forEach {
                val files = content(it.id) as? ClipContent.Files ?: return null
                used += files.paths
            }
        }
        return used
    }

    fun item(id: String): ClipItem? =
        call("item", { ok -> if (ok is JsonNull) null else item(ok.jsonObject) }) { put("id", id) }.value

    private fun item(row: JsonObject): ClipItem {
        fun text(name: String) = row.getValue(name).jsonPrimitive.content
        fun flag(name: String) = row.getValue(name).jsonPrimitive.boolean
        fun number(name: String) = row.getValue(name).jsonPrimitive.long
        return ClipItem(
            id = text("id"),
            kind = when (text("kind")) {
                "text" -> ClipKind.Text
                "photo" -> ClipKind.Photo
                "video" -> ClipKind.Video
                else -> ClipKind.File
            },
            private = flag("private"),
            saved = flag("saved"),
            title = row.getValue("title").takeUnless { it is JsonNull }?.jsonPrimitive?.content,
            copied = number("copied"),
            preview = text("preview"),
            width = number("width").toInt(),
            height = number("height").toInt(),
            fileCount = number("file_count").toInt(),
            fileBytes = number("file_bytes"),
            fromPhone = flag("from_phone"),
            away = flag("away"),
            hasThumb = flag("has_thumb"),
            from = row["from"].takeUnless { it is JsonNull }?.jsonPrimitive?.content,
        )
    }

    fun content(id: String): ClipContent? = call("content", { ok ->
        val content = ok.jsonObject
        when (content.getValue("type").jsonPrimitive.content) {
            "text" -> ClipContent.Text(content.getValue("text").jsonPrimitive.content)
            "image" -> ClipContent.Image(
                content.getValue("width").jsonPrimitive.int,
                content.getValue("height").jsonPrimitive.int,
            )
            else -> ClipContent.Files(content.getValue("paths").jsonArray.map { it.jsonPrimitive.content })
        }
    }) { put("id", id) }.value

    fun image(id: String): ByteArray? = native.clipImage(id).takeIf { it.isNotEmpty() }

    fun thumb(id: String): ByteArray? = native.clipThumb(id).takeIf { it.isNotEmpty() }

    fun pin(id: String) = done("pin") { put("id", id) }

    fun addSaved(title: String, text: String) = done("add_saved") {
        put("title", title)
        put("text", text)
    }

    fun remove(id: String, tab: ClipTab) = done("remove") {
        put("id", id)
        put("tab", tab.wire)
    }

    fun clean() = done("clean")

    fun kept(): KeptClips = call("copied", { ok ->
        KeptClips(ok.jsonObject.time("before"), ok.jsonObject.time("after"))
    }).value ?: KeptClips()

    private fun JsonObject.time(name: String) = get(name)?.takeUnless { it is JsonNull }?.jsonPrimitive?.long

    /** Put the one from before the update in the place of this history. */
    @Synchronized
    fun goBack(): Boolean {
        if (!done("go_back")) return false
        isOpen = false
        return ensureOpen()
    }

    /** Delete one of the two before its time. */
    fun deleteKept(after: Boolean) = done("delete_copy") { put("after", after) }

    /** Forget how far sync got, for a newly paired PC. */
    fun forget() = done("forget")

    // The link. Two sessions are used: one only waits, the other does the rest.

    fun connect(identity: ByteArray, record: String): Reply<Connected> = answer(native.open(identity, record)) { ok ->
        Connected(
            ok.jsonObject.getValue("handle").jsonPrimitive.long,
            ok.jsonObject.getValue("record").toString(),
        )
    }

    fun disconnect(handle: Long) = native.close(handle)

    /** With [holdPictures], as on mobile data, pictures wait in both directions. */
    fun sync(handle: Long, holdPictures: Boolean = false): Reply<Synced> = call("sync", { ok ->
        Synced(
            ok.jsonObject.getValue("changed").jsonPrimitive.int,
            ok.jsonObject.getValue("newest").takeUnless { it is JsonNull }?.jsonPrimitive?.content,
        )
    }) {
        put("handle", handle)
        put("hold_pictures", holdPictures)
    }

    /** The person sent this item on purpose: it goes even where pictures wait. */
    fun sendNow(id: String) {
        call("send_now", { Unit }) { put("id", id) }
    }

    fun await(handle: Long, seconds: Int): Reply<News> = call("wait", { ok ->
        News(
            ok.jsonObject.getValue("changes").jsonPrimitive.boolean,
            ok.jsonObject.getValue("wanted").jsonArray.map { it.jsonPrimitive.content },
            ok.jsonObject["offered"]?.jsonArray.orEmpty().map { it.jsonPrimitive.content },
        )
    }) {
        put("handle", handle)
        put("secs", seconds)
        put("takes_files", true)
    }

    /** Stop fetching a file the PC sent, and tell the PC. */
    fun refuseOffer(handle: Long, id: String, into: File): Reply<Unit> {
        again -= id
        return call("refuse_offer", { Unit }) {
            put("handle", handle)
            put("id", id)
            put("folder", into.path)
        }
    }

    private fun step(ok: JsonElement) = Step(
        ok.jsonObject.getValue("state").jsonPrimitive.content,
        ok.jsonObject["done"]?.jsonPrimitive?.long ?: 0,
        ok.jsonObject["total"]?.jsonPrimitive?.long ?: 0,
    )

    fun upload(handle: Long, id: String): Reply<Step> = call("upload", ::step) {
        put("handle", handle)
        put("id", id)
    }

    /** Items to be fetched although they were here once: their files are gone. */
    private val again = ConcurrentHashMap.newKeySet<String>()

    fun fetchAgain(id: String) {
        again += id
    }

    fun download(handle: Long, id: String, into: File): Reply<Step> {
        val answer = call("download", ::step) {
            put("handle", handle)
            put("id", id)
            put("folder", into.path)
            put("again", id in again)
        }
        if (answer is Reply.Ok && answer.value.state != "going") again -= id
        return answer
    }

    /** Make this connection one for files; `false` from an older PC, and then it is closed. */
    fun openFiles(handle: Long, up: Boolean): Reply<Boolean> =
        call("files_open", { ok -> ok.jsonObject.getValue("own").jsonPrimitive.boolean }) {
            put("handle", handle)
            put("up", up)
        }

    private fun moved(ok: JsonElement) = ok.jsonArray.map { row ->
        Carried(
            row.jsonObject.getValue("id").jsonPrimitive.content,
            step(row),
            row.jsonObject["note"]?.jsonPrimitive?.content,
        )
    }

    /** Fetch these for a moment, each into its folder, and say what has become of them. */
    fun fetchFiles(handle: Long, items: List<Pair<String, File>>): Reply<List<Carried>> {
        val answer = call("files_fetch", ::moved) {
            put("handle", handle)
            putJsonArray("items") {
                items.forEach { (id, into) ->
                    add(buildJsonObject {
                        put("id", id)
                        put("folder", into.path)
                        put("again", id in again)
                    })
                }
            }
        }
        answer.value?.forEach { if (it.step.state != "going") again -= it.id }
        return answer
    }

    /** The same, to the PC. */
    fun giveFiles(handle: Long, ids: List<String>): Reply<List<Carried>> = call("files_give", ::moved) {
        put("handle", handle)
        putJsonArray("ids") { ids.forEach { add(it) } }
    }

    fun cancelDownload(id: String, into: File) {
        again -= id
        done("cancel_download") {
            put("id", id)
            put("folder", into.path)
        }
    }

    private companion object {
        const val KEY_BYTES = 32
        const val PAGE = 200
    }
}
