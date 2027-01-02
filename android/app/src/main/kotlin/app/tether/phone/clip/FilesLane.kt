package app.tether.phone.clip

import java.io.File
import java.util.concurrent.locks.Lock
import kotlin.concurrent.thread
import kotlin.concurrent.withLock

/** What a [FilesLane] says, on its own thread. Progress comes a few times a second. */
interface LaneEars {
    fun moved(lane: FilesLane, moved: List<Carried>)

    /** The connection is gone, or was never made. What had arrived stays. */
    fun lost(lane: FilesLane, code: String)

    /** The PC is too old for this: files go piece by piece. */
    fun old(lane: FilesLane)
}

/**
 * Files to the PC ([up]) or from it, on a connection of their own, so that they fill the network
 * without the clipboard waiting behind them. It has one thread and one connection, made with the
 * first item and closed [LINGER_MS] after the last. Once it is [over] a new one is needed.
 */
class FilesLane(
    private val store: ClipStore,
    val up: Boolean,
    private val incoming: File,
    /** Whose files they are, and where that PC is now. */
    private val pairing: Pairing,
    private val record: String,
    /** Held while one of its kind is at work: two must never write to one file. */
    private val turn: Lock,
    private val ears: LaneEars,
) {
    private val lock = Object()
    private val ids = LinkedHashSet<String>()
    private var handle: Long? = null
    /** One was taken off, which the core has still to hear. */
    private var less = false
    private var started = false
    private var over = false

    /** `false`: too late, this one has ended. */
    fun add(id: String): Boolean = synchronized(lock) {
        if (over) return false
        if (ids.add(id)) lock.notifyAll()
        if (!started) {
            started = true
            thread(name = if (up) "tether-files-up" else "tether-files-down", isDaemon = true, block = ::work)
        }
        true
    }

    /** Not wanted any more: the core gives it up with its next step. */
    fun remove(id: String) = synchronized(lock) {
        if (ids.remove(id)) {
            less = true
            lock.notifyAll()
        }
    }

    /** Ends it, also from under a step that is waiting for the PC. */
    fun close() {
        val open = synchronized(lock) {
            over = true
            lock.notifyAll()
            handle.also { handle = null }
        }
        open?.let(store::disconnect)
    }

    private fun work() = turn.withLock {
        try {
            val lost = runCatching(::carry).getOrElse { "unreachable" }
            val told = synchronized(lock) { over }
            close()
            if (lost != null && !told) ears.lost(this, lost)
        } finally {
            close()
        }
    }

    /** What is to be carried now; `null` when this is over. Waits a while for something new. */
    private fun next(): List<String>? = synchronized(lock) {
        val until = System.nanoTime() + LINGER_MS * 1_000_000
        while (ids.isEmpty() && !less && !over) {
            val left = (until - System.nanoTime()) / 1_000_000
            if (left <= 0) over = true else lock.wait(left)
        }
        less = false
        if (over) null else ids.toList()
    }

    /** Until nothing is left; otherwise why it broke off. */
    private fun carry(): String? {
        val made = when (val answer = store.connect(pairing.identity, record, pairing.link)) {
            is Reply.Ok -> answer.value.handle
            is Reply.Failed -> return answer.code
        }
        val closed = synchronized(lock) {
            if (!over) handle = made
            over
        }
        if (closed) {
            store.disconnect(made)
            return null
        }
        when (val answer = store.openFiles(made, up)) {
            is Reply.Failed -> return answer.code
            is Reply.Ok -> if (!answer.value) {
                val told = synchronized(lock) { over.also { over = true } }
                if (!told) ears.old(this)
                return null
            }
        }
        while (true) {
            val now = next() ?: return null
            val full = if (up) emptyList() else now.filterNot(::hasRoom)
            if (full.isNotEmpty()) {
                say(full.map { Carried(it, Step("failed")) })
                continue
            }
            val step = if (up) store.giveFiles(made, now) else store.fetchFiles(made, now.map { it to folder(it) })
            when (step) {
                is Reply.Ok -> say(step.value)
                is Reply.Failed -> return step.code
            }
        }
    }

    private fun folder(id: String) = File(incoming, id)

    /** The size the PC states is not trusted to say how much room this takes. */
    private fun hasRoom(id: String) =
        folder(id).apply { mkdirs() }.usableSpace >= CaptureLimits.SPARE_BYTES

    private fun say(moved: List<Carried>) {
        // Cancelled meanwhile: nobody asks any more.
        val known = synchronized(lock) {
            moved.filter { it.id in ids }.onEach { if (it.step.state != "going") ids.remove(it.id) }
        }
        if (known.isNotEmpty()) ears.moved(this, known)
    }

    private companion object {
        /** More may be sent right after; an idle connection costs the phone nothing for so long. */
        const val LINGER_MS = 10_000L
    }
}
