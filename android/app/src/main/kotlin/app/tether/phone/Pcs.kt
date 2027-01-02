package app.tether.phone

import android.content.Intent
import android.net.Uri
import app.tether.phone.data.KeystoreBox
import app.tether.phone.data.PcEntry
import app.tether.phone.data.PcList
import app.tether.phone.data.SecretBox
import app.tether.phone.data.pcIdOfFingerprint
import app.tether.phone.link.AndroidNetwork
import app.tether.phone.link.Answer
import app.tether.phone.link.Link
import app.tether.phone.link.LinkCode
import app.tether.phone.link.NativeLink
import app.tether.phone.link.NetworkGate
import app.tether.phone.ui.setup.fingerprintInCode
import app.tether.phone.widget.TetherWidget
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import java.io.IOException

/**
 * The paired PCs, and which of them is in use. Only that one has connections that stay; another is
 * there for a widget's press. To be used from the main thread.
 */
class Pcs(
    private val app: TetherApp,
    private val box: SecretBox = KeystoreBox(),
    private val core: Link = NativeLink(),
) {
    /** The network that sockets use is a setting of the whole process, whichever PC they are for. */
    private val gate = NetworkGate(AndroidNetwork(app))
    private val list = PcList(app.noBackupFilesDir, app.settings::giveWidgets)
    /** One object for each, made when it is first asked for. */
    private val made = HashMap<String, Pc>()
    private val inUse = MutableStateFlow(find(list.now.chosen ?: NOBODY))

    /** The PC in use; `null` while none is paired. */
    val current: StateFlow<Pc?> = inUse

    private var visible = false

    /** The folder names of everything that is kept for each, see [Pc.id]. */
    fun ids(): List<String> = list.now.pcs.map { it.id }

    /**
     * The PC that a widget or a notification was made for, `null` if it is gone: then the press is
     * nobody's. Without an [id] it is from before there were several, and the first PC's.
     */
    @Synchronized
    fun find(id: String?): Pc? {
        val entry = list.now.run { find(id ?: first) } ?: return null
        return made.getOrPut(entry.id) { make(entry) }
    }

    private fun make(entry: PcEntry) = Pc(app, entry, box, core, gate) { TetherWidget.update(app) }

    /** The app can be seen, or no longer. */
    fun setVisible(now: Boolean) {
        visible = now
        current.value?.repository?.setVisible(now)
    }

    // Pairing.

    /** One that is not paired yet, and how many questions to it are still out. */
    private class Candidate(val pc: Pc) {
        var asked = 0
    }

    private var candidate: Candidate? = null

    /**
     * Pair with the PC whose code was scanned, which then takes the place of the one in use. Nothing of
     * that one is touched before the new PC has said yes. `null`: it was cancelled.
     */
    suspend fun pair(code: String, phoneName: String): Answer<Unit>? {
        val id = fingerprintInCode(code)?.let(::pcIdOfFingerprint) ?: return Answer.Error(LinkCode.BadCode)
        // Only the last code counts.
        cancelPairing()
        find(id)?.let { same ->
            // Once more: its key and all that is kept of it stay.
            return same.repository.pair(code, phoneName).also {
                if (it is Answer.Ok) if (same === current.value) app.pairedAgain(same) else choose(same)
            }
        }
        val mine = candidate?.takeIf { it.pc.id == id } ?: Candidate(make(list.placeFor(id)))
        candidate = mine
        mine.asked++
        val answer = mine.pc.repository.pair(code, phoneName)
        mine.asked--
        if (answer is Answer.Ok && candidate === mine) {
            candidate = null
            return take(mine.pc)
        }
        if (mine.asked == 0 && !uses(mine.pc)) {
            if (candidate === mine) candidate = null
            // In the folder `pc` the key is left for the next code, as it always was.
            if (mine.pc.entry.folder != PcEntry.FIRST) mine.pc.store.discard()
        }
        return answer.takeUnless { it is Answer.Ok }
    }

    /** Stop waiting for a pairing: its answer will be thrown away. */
    fun cancelPairing() {
        candidate?.pc?.repository?.cancelPairing()
        current.value?.repository?.cancelPairing()
    }

    /** Whether [pc] is one of the paired ones, and not only was. */
    @Synchronized
    private fun uses(pc: Pc) = made[pc.id] === pc

    private fun take(next: Pc): Answer<Unit> {
        val old = current.value
        try {
            if (old == null) {
                list.add(next.entry)
            } else {
                // Entered by hand, and not said by any PC: they stay until the person changes them.
                old.store.awayByHand().takeIf { it.isNotEmpty() }?.let(next.store::saveAwayByHand)
                old.store.wakeHelper().takeIf { it.isNotEmpty() }?.let(next.store::saveWakeHelper)
            }
        } catch (e: IOException) {
            next.store.discard()
            return Answer.Error(LinkCode.Failed)
        }
        if (old != null) {
            leave(old)
            old.store.discard()
            handOver {
                app.settings.giveWidgets(old.id, next.id)
                list.replace(old.id, next.entry)
            }
            app.forgets(old.entry)
        }
        app.forgets(next.entry)
        synchronized(this) {
            old?.let { made.remove(it.id) }
            made[next.id] = next
        }
        use(next)
        return Answer.Ok(Unit)
    }

    /**
     * The widgets and the list change as one for whoever draws: a widget of nobody in particular is tied to
     * the only PC in the list when it is drawn, and that must not be the one that goes.
     */
    private inline fun handOver(change: () -> Unit) = synchronized(TetherWidget.drawing, change)

    /** "Remove this PC": forget it and this phone's key for it. */
    suspend fun remove(pc: Pc) {
        if (!uses(pc)) return
        if (pc === current.value) leave(pc)
        pc.repository.forget()
        // Another may have taken its place while it finished what it was at.
        if (!uses(pc)) return
        // Coming back to the app meanwhile started it once more.
        pc.repository.leave()
        pc.store.discard()
        handOver {
            // First this: with nobody in the list any more, no later start knows whose they were.
            if (list.now.pcs.size == 1) app.settings.giveWidgets(pc.id, null)
            list.remove(pc.id)
        }
        app.forgets(pc.entry)
        synchronized(this) { made.remove(pc.id) }
        if (pc === current.value) use(find(list.now.chosen ?: NOBODY)) else TetherWidget.update(app)
    }

    /** Use another of the paired PCs. */
    fun choose(pc: Pc) {
        val old = current.value
        if (pc === old || find(pc.id) !== pc) return
        leave(old)
        list.choose(pc.id)
        use(pc)
    }

    /** Everything that runs for it ends, before anything begins for another. */
    private fun leave(old: Pc?) {
        if (old == null) return
        old.repository.leave()
        app.leaves()
    }

    private fun use(next: Pc?) {
        inUse.value = next
        app.uses()
        next?.repository?.setVisible(visible)
        TetherWidget.update(app)
    }

    private companion object {
        /** No PC has this id. */
        const val NOBODY = ""
    }
}

internal const val EXTRA_PC = "pc"

/** For this PC alone, whichever is in use when it arrives. Two that differ only in this are two to Android. */
fun Intent.ofPc(id: String?): Intent =
    if (id == null) this else setData(Uri.parse("tether-pc://$id")).putExtra(EXTRA_PC, id)

/** For [Pcs.find]; `null` in one from before there were several. */
fun pcOf(intent: Intent): String? = intent.getStringExtra(EXTRA_PC)
