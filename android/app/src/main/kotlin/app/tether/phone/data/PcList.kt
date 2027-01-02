package app.tether.phone.data

import android.util.AtomicFile
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.security.MessageDigest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.addJsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray

/**
 * What a PC is called on this phone, for as long as it has the same key: in names of folders and
 * settings and in the widgets' links, where nothing a PC says may appear as it is. `null` from a
 * record that cannot be read.
 */
fun pcId(record: String): String? = runCatching {
    idOf(Json.parseToJsonElement(record).jsonObject.getValue("pc").toString())
}.getOrNull()

/** The same of the PC with this [fingerprint], as it is in its code for pairing. */
fun pcIdOfFingerprint(fingerprint: String): String = idOf(JsonPrimitive(fingerprint.lowercase()).toString())

private fun idOf(key: String): String =
    MessageDigest.getInstance("SHA-256").digest(key.encodeToByteArray()).take(16).joinToString("") { "%02x".format(it) }

/** One paired PC. */
data class PcEntry(
    val id: String,
    /** Where its [PcStore] is, in the app's private folder. */
    val folder: String,
    /** Where its clipboard sync keeps how far it got. */
    val sync: String = SYNC,
) {
    /** What belongs to it in settings that were there for one PC only ends with this: nothing for the first. */
    val suffix get() = if (folder == FIRST) "" else "_$id"

    companion object {
        /** The folder from when there was one PC. */
        const val FIRST = "pc"
        /** While the one PC in use syncs, there is one of these. */
        const val SYNC = "clip/sync.json"
    }
}

/**
 * Which PCs are paired, in `pcs.json`. What belongs to one of them is in its own folder: `pc` for the
 * first, where the app that knew one PC only kept it and still finds it, and `pcs/<id>` for others.
 * Without the file, or with one that cannot be read, the folders say which there are.
 */
class PcList(
    private val root: File,
    /**
     * An older app that ran in between has paired another PC in the folder `pc`, or removed it (`null`).
     * Called before that is written down, so that it comes again if the app ends here.
     */
    private val changedOutside: (was: String, now: String?) -> Unit = { _, _ -> },
) {
    data class Now(
        val pcs: List<PcEntry> = emptyList(),
        /** The one in use. */
        val chosen: String? = null,
        /** The one that widgets from before there were several belong to. */
        val first: String? = null,
    ) {
        fun find(id: String?) = pcs.firstOrNull { it.id == id }
    }

    private val file = AtomicFile(File(root, FILE))

    @get:Synchronized
    var now: Now = load()
        private set

    /** Where a PC that is not in the list would be kept. */
    @Synchronized
    fun placeFor(id: String): PcEntry =
        PcEntry(id, if (now.pcs.none { it.folder == PcEntry.FIRST }) PcEntry.FIRST else "$OTHERS/$id")

    /**
     * [entry] is paired now, and in use. A phone with no room left keeps the list it had; only the
     * folder `pc` says by itself at the next start who is in it.
     */
    @Throws(IOException::class)
    @Synchronized
    fun add(entry: PcEntry) {
        val next = Now(now.pcs + entry, entry.id, if (now.pcs.isEmpty()) entry.id else now.first)
        try {
            write(next)
        } catch (e: IOException) {
            if (entry.folder != PcEntry.FIRST) throw e
        }
        now = next
    }

    /**
     * [entry] is paired in the place of [old], whose folder is cleared already. Ended before this, or with
     * no room left, the next start finds the one folder that there is.
     */
    @Synchronized
    fun replace(old: String, entry: PcEntry) {
        now = Now(
            now.pcs.map { if (it.id == old) entry else it },
            entry.id,
            if (now.first == old) entry.id else now.first,
        )
        runCatching { write(now) }
    }

    /** Its folder is cleared already; a phone with no room left finds that out at the next start. */
    @Synchronized
    fun remove(id: String) {
        val pcs = now.pcs.filter { it.id != id }
        val next = Now(
            pcs,
            chosen = now.chosen.takeIf { it != id } ?: pcs.firstOrNull()?.id,
            // With others left, its widgets do nothing. After the last one they are of whoever comes next.
            first = now.first.takeIf { it != id },
        )
        now = next
        runCatching { write(next) }
    }

    @Synchronized
    fun choose(id: String) {
        if (now.find(id) == null || now.chosen == id) return
        now = now.copy(chosen = id)
        runCatching { write(now) }
    }

    /** What a folder says about its PC. */
    private sealed interface Found {
        data class Pc(val id: String) : Found
        data object Nothing : Found
        /** There is something, and it cannot be read just now. It is left alone. */
        data object Unreadable : Found
    }

    private fun look(folder: String): Found {
        val record = File(File(root, folder), "pc.json")
        return try {
            pcId(AtomicFile(record).readFully().decodeToString())?.let(Found::Pc) ?: Found.Unreadable
        } catch (e: FileNotFoundException) {
            if (record.exists()) Found.Unreadable else Found.Nothing
        } catch (e: IOException) {
            Found.Unreadable
        }
    }

    private fun load(): Now {
        val kept = read()
        // Nobody left of those in the list: then perhaps one that had just taken another's place.
        val now = kept?.let(::asInFolders)?.takeIf { it.pcs.isNotEmpty() } ?: fromFolders()
        if (now != kept && (kept != null || now.pcs.isNotEmpty())) runCatching { write(now) }
        // Of a PC that was being paired or removed when the app ended.
        File(root, OTHERS).listFiles().orEmpty()
            .filter { folder -> now.pcs.none { it.folder == "$OTHERS/${folder.name}" } }
            .filter { look("$OTHERS/${it.name}") != Found.Unreadable }
            .forEach { it.deleteRecursively() }
        return now
    }

    private fun read(): Now? = try {
        val all = Json.parseToJsonElement(file.readFully().decodeToString()).jsonObject
        fun JsonObject.text(key: String) = get(key)?.jsonPrimitive?.contentOrNull
        val pcs = all.getValue("pcs").jsonArray.map { one ->
            val id = one.jsonObject.text("id")!!
            val folder = one.jsonObject.text("link")!!
            // Whatever it says, it is never another path.
            require(ID.matches(id) && (folder == PcEntry.FIRST || folder == "$OTHERS/$id"))
            PcEntry(id, folder, one.jsonObject.text("sync") ?: PcEntry.SYNC)
        }
        require(pcs.distinctBy { it.id }.size == pcs.size && pcs.distinctBy { it.folder }.size == pcs.size)
        Now(pcs, all.text("chosen"), all.text("first"))
    } catch (e: Exception) {
        null
    }

    private fun write(now: Now) {
        val text = buildJsonObject {
            putJsonArray("pcs") {
                now.pcs.forEach {
                    addJsonObject {
                        put("id", it.id)
                        put("link", it.folder)
                        put("sync", it.sync)
                    }
                }
            }
            put("chosen", now.chosen)
            put("first", now.first)
        }
        root.mkdirs()
        val out = file.startWrite()
        try {
            out.write(text.toString().encodeToByteArray())
            file.finishWrite(out)
        } catch (e: IOException) {
            file.failWrite(out)
            throw e
        }
    }

    private fun fromFolders(): Now {
        val others = File(root, OTHERS).list().orEmpty().sorted().filter { look("$OTHERS/$it") == Found.Pc(it) }
        val first = (look(PcEntry.FIRST) as? Found.Pc)?.id
        val pcs = listOfNotNull(first?.let { PcEntry(it, PcEntry.FIRST) }) +
            others.filter { it != first }.map { PcEntry(it, "$OTHERS/$it") }
        // The one that was paired last is most likely the one in use.
        val chosen = pcs.maxByOrNull { pairedAt(it.folder) }?.id
        return Now(pcs, chosen, first ?: pcs.singleOrNull()?.id)
    }

    private fun pairedAt(folder: String): Long = try {
        AtomicFile(File(File(root, folder), "paired_at")).readFully().decodeToString().toLongOrNull() ?: 0
    } catch (e: IOException) {
        0
    }

    /** An older app knows only the folder `pc`, and may have paired or removed a PC there since. */
    private fun asInFolders(kept: Now): Now {
        var pcs = kept.pcs.filter { it.folder == PcEntry.FIRST || look(it.folder) != Found.Nothing }
        var chosen = kept.chosen
        var first = kept.first
        val entry = pcs.firstOrNull { it.folder == PcEntry.FIRST }
        when (val found = look(PcEntry.FIRST)) {
            Found.Unreadable -> Unit
            Found.Nothing -> if (entry != null) {
                changedOutside(entry.id, null)
                pcs = pcs - entry
            }
            is Found.Pc -> if (entry?.id != found.id) {
                entry?.let { changedOutside(it.id, found.id) }
                // The same PC twice: the older app's pairing is the later one.
                pcs = listOf(PcEntry(found.id, PcEntry.FIRST)) + pcs.filter { it != entry && it.id != found.id }
                chosen = found.id
                first = found.id
            }
        }
        if (pcs.none { it.id == chosen }) chosen = pcs.firstOrNull()?.id
        if (pcs.none { it.id == first }) first = null
        return Now(pcs, chosen, first)
    }

    private companion object {
        const val FILE = "pcs.json"
        const val OTHERS = "pcs"
        val ID = Regex("[0-9a-f]{32}")
    }
}
