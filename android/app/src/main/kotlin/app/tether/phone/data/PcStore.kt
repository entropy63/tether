package app.tether.phone.data

import android.util.AtomicFile
import app.tether.phone.link.Answers
import app.tether.phone.link.OutputUse
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import java.io.File
import java.io.IOException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

/**
 * What the phone keeps about one PC, all in app-private files: the identity (sealed),
 * the PC record from the core, and the last seen status for the widget.
 * Nothing here is ever logged.
 */
class PcStore(
    private val folder: File,
    private val box: SecretBox,
    private val clock: () -> Long = System::currentTimeMillis,
    /**
     * The widget shows what is stored here, so it hears about every change. Never called under this
     * store's lock: a widget looks into the stores of other PCs too.
     */
    private val onStatusChanged: () -> Unit = {},
) {
    private val identityFile = AtomicFile(File(folder, "identity.bin"))
    private val recordFile = AtomicFile(File(folder, "pc.json"))
    private val stateFile = AtomicFile(File(folder, "state.json"))
    private val outputsFile = AtomicFile(File(folder, "outputs.json"))
    private val statusFile = AtomicFile(File(folder, "status"))
    private val pairedFile = AtomicFile(File(folder, "paired_at"))
    private val awayFile = AtomicFile(File(folder, "away"))
    private val helperFile = AtomicFile(File(folder, "wake_through"))
    private val forgottenFile = File(folder, "forgotten")
    @Volatile private var gone = false

    /** Does [work], and tells of it afterwards if there is something to tell. */
    private inline fun changes(work: () -> Boolean) {
        if (synchronized(this) { work() }) onStatusChanged()
    }

    @Synchronized
    fun identity(): ByteArray? = read(identityFile)?.let(box::open)

    @Synchronized
    fun saveIdentity(identity: ByteArray) = write(identityFile, box.seal(identity))

    @Synchronized
    fun record(): String? = read(recordFile)?.decodeToString()

    fun saveRecord(record: String) = changes { record != record() && rebuildable(recordFile, record) }

    fun savePaired(record: String) = changes {
        forgottenFile.delete()
        stateFile.delete()
        outputsFile.delete()
        statusFile.delete()
        write(pairedFile, clock().toString().encodeToByteArray())
        write(recordFile, record.encodeToByteArray())
        true
    }

    /** The away address entered by hand in Settings, or empty. */
    @Synchronized
    fun awayByHand(): String = read(awayFile)?.decodeToString().orEmpty()

    @Synchronized
    fun saveAwayByHand(address: String) {
        if (!gone) write(awayFile, address.trim().encodeToByteArray())
    }

    /** The address of the other computer that can wake the PC, or empty. */
    @Synchronized
    fun wakeHelper(): String = read(helperFile)?.decodeToString().orEmpty()

    @Synchronized
    fun saveWakeHelper(address: String) {
        if (!gone) write(helperFile, address.trim().encodeToByteArray())
    }

    @Synchronized
    fun pairedAt(): Long? = read(pairedFile)?.decodeToString()?.toLongOrNull()

    /** Which pairing this is: the PC and when it was paired. `null` without one. */
    @Synchronized
    fun stamp(): String? = record()?.let {
        val pc = runCatching { Json.parseToJsonElement(it).jsonObject["pc"].toString() }.getOrNull()
        "$pc ${pairedAt()}"
    }

    var forgotten: Boolean
        get() = !gone && forgottenFile.exists()
        set(value) {
            if (gone) return
            if (value) {
                folder.mkdirs()
                // On a full phone the PC simply says it again next time.
                runCatching { forgottenFile.createNewFile() }
            } else {
                forgottenFile.delete()
            }
        }

    @Synchronized
    fun lastState(): PcState? = read(stateFile)?.decodeToString()?.let(Answers::storedState)

    fun saveLastState(state: PcState) = changes {
        // The countdown changes on every poll and a call is over in a minute; only the
        // rest is worth writing.
        val json = state.copy(timer = null, ring = null).toJson()
        json != read(stateFile)?.decodeToString() && rebuildable(stateFile, json)
    }

    /** Which sound outputs this PC used last. */
    @Synchronized
    fun outputUse(): OutputUse = read(outputsFile)?.decodeToString()?.let { text ->
        runCatching {
            val ids = Json.parseToJsonElement(text).jsonObject
            fun id(key: String) = ids[key]?.jsonPrimitive?.contentOrNull
            OutputUse(id("now"), id("before"))
        }.getOrNull()
    } ?: OutputUse()

    @Synchronized
    fun saveOutputUse(use: OutputUse) {
        val ids = buildJsonObject {
            put("now", use.now)
            put("before", use.before)
        }
        rebuildable(outputsFile, ids.toString())
    }

    @Synchronized
    fun status(): Phase? = read(statusFile)?.decodeToString()?.let { name ->
        Phase.entries.firstOrNull { it.name == name }
    }

    fun saveStatus(phase: Phase) = changes { phase != status() && rebuildable(statusFile, phase.name) }

    fun clear() = changes {
        empty()
        true
    }

    /** The record first: ended in here, what is left is the remains of a PC, and not a PC without its key. */
    private fun empty() {
        listOf(
            recordFile, identityFile, stateFile, outputsFile, statusFile, pairedFile, awayFile, helperFile,
        ).forEach { it.delete() }
        forgottenFile.delete()
    }

    /**
     * This PC is no longer paired, and the folder may be another's next. Whoever still holds this object
     * finds nothing in it from now on, and writes nothing.
     */
    @Synchronized
    fun discard() {
        if (gone) return
        empty()
        gone = true
        // Not if there is anything else in it.
        folder.delete()
    }

    private fun read(file: AtomicFile): ByteArray? = try {
        if (gone) null else file.readFully()
    } catch (e: IOException) {
        null
    }

    /**
     * For what the next connection tells again: a phone with no room left keeps the old
     * copy instead of closing the app. The pairing itself does throw.
     */
    private fun rebuildable(file: AtomicFile, text: String): Boolean = try {
        write(file, text.encodeToByteArray())
        true
    } catch (e: IOException) {
        false
    }

    private fun write(file: AtomicFile, bytes: ByteArray) {
        if (gone) throw IOException("No longer paired")
        folder.mkdirs()
        val out = file.startWrite()
        try {
            out.write(bytes)
            file.finishWrite(out)
        } catch (e: IOException) {
            file.failWrite(out)
            throw e
        }
    }
}
