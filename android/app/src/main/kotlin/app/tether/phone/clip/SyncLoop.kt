package app.tether.phone.clip

import app.tether.phone.link.Link
import java.io.File
import java.util.Locale
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.thread

/** The PC in use as sync needs it, and the [link] to just this one. [stamp] changes with every new pairing. */
class Pairing(
    val identity: ByteArray,
    val record: String,
    val stamp: String,
    val link: Link? = null,
    /** What to do with a new address of it. */
    val keep: (record: String) -> Unit = {},
) {
    override fun toString() = "Pairing"
}

/** What the loop asks of the app. All of it is called on the loop's own thread. */
interface SyncHost {
    fun conditions(): Conditions

    /** On mobile data, or another network where data counts. */
    fun metered(): Boolean = false

    /** `null` when no PC is paired. A new pairing also makes the history forget the old PC. */
    fun pairing(): Pairing?

    /** The PC was reached; [record] may hold a new address for it. */
    fun connected(pairing: Pairing, record: String)

    fun status(status: SyncStatus)

    /** The history changed. */
    fun changed()

    /** Something just copied on the PC: it becomes the phone's clipboard. */
    fun newest(id: String)

    /** What changed on the phone has reached the PC. */
    fun sent() {}

    /** `null` takes the item off the list of transfers. */
    fun transfer(id: String, transfer: Transfer?)

    /** As [transfer], for a file the PC sent, which no one here has tapped. */
    fun receiving(id: String, transfer: Transfer?) = transfer(id, transfer)

    /** A transfer finished: move its files where the person finds them. */
    fun downloaded(id: String)

    /** How fast a finished transfer was: for the log, without names or addresses. */
    fun note(line: String) {}
}

/**
 * Sync with the PC, as docs/sync-protocol.md describes: one thread does the sending,
 * receiving and transfers on one connection, and another only waits for news on a
 * second one. Files go on connections of their own ([FilesLane]); only to an older PC do they
 * go piece by piece on the first one. Nothing here polls: with nothing to do, all threads sleep.
 */
class SyncLoop(
    private val store: ClipStore,
    private val host: SyncHost,
    private val incoming: File,
    private val clock: () -> Long = { System.nanoTime() / 1_000_000 },
) {
    private sealed interface Event {
        /** Something was copied, pinned or deleted on the phone. */
        data object Changed : Event
        /** The screen, network, permissions or pairing may be different now. */
        data object Poke : Event
        /** Another network: the connections may be on one that is gone. */
        data object Moved : Event
        data object Stop : Event
        class Want(val id: String) : Event
        class Cancel(val id: String) : Event
        class Heard(val generation: Int, val news: News) : Event
        class Broken(val generation: Int, val code: String) : Event
        class OnLane(val lane: FilesLane, val moved: List<Carried>) : Event
        /** [code] `null`: the PC is too old for such a connection. */
        class LaneEnded(val lane: FilesLane, val code: String?) : Event
    }

    private class Run(val events: LinkedBlockingQueue<Event>) {
        @Volatile var stopped = false
        private val open = mutableSetOf<Long>()
        private var lanes = emptyList<FilesLane>()

        /** `false`: it has been [hungUp] meanwhile, and the connection is not to be used. */
        @Synchronized
        fun opened(handle: Long) = !stopped.also { if (!it) open += handle }

        @Synchronized
        fun carries(now: List<FilesLane>) = !stopped.also { if (!it) lanes = now }

        @Synchronized
        fun closed() {
            open.clear()
            lanes = emptyList()
        }

        /** Shuts what is open, also from under a call that waits. */
        fun hangUp(store: ClipStore) {
            val (handles, files) = synchronized(this) {
                stopped = true
                (open.toList() to lanes).also { closed() }
            }
            files.forEach(FilesLane::close)
            handles.forEach(store::disconnect)
        }
    }

    private var run: Run? = null

    private val downTurn = ReentrantLock()
    private val upTurn = ReentrantLock()

    // Kept between runs, so that a transfer asked for just before the start is not lost.
    private var events = LinkedBlockingQueue<Event>()

    @Synchronized
    fun start() {
        if (run != null) return
        val next = Run(events)
        run = next
        thread(name = "tether-clip-sync", isDaemon = true) { Worker(next).work() }
    }

    @Synchronized
    fun stop() {
        val old = run ?: return
        run = null
        old.stopped = true
        old.events.put(Event.Stop)
        // The old thread may still be in a call: it must not take the new one's events.
        events = LinkedBlockingQueue()
    }

    /** As [stop], and every connection ends at once: another PC is used from now on. */
    fun leave() {
        val old = synchronized(this) { run.also { stop() } } ?: return
        old.hangUp(store)
    }

    @Synchronized
    fun running() = run != null

    @Synchronized
    private fun send(event: Event) = events.put(event)

    fun localChange() {
        if (running()) send(Event.Changed)
    }

    fun poke() {
        if (running()) send(Event.Poke)
    }

    fun moved() {
        if (running()) send(Event.Moved)
    }

    fun want(id: String) = send(Event.Want(id))

    fun cancel(id: String) = send(Event.Cancel(id))

    /** The state of one run of the loop, used by its thread only. */
    private inner class Worker(private val run: Run) {
        /** For sync and transfers. */
        private var work: Long? = null
        /** For waiting. */
        private var listen: Long? = null
        @Volatile private var generation = 0
        private var permit = Semaphore(0)
        private var waiter: Thread? = null

        private var check = true
        private var needSync = false
        /** A change made on the phone waits for the next sync. */
        private var toSend = false
        /** This connection has carried a sync, so losing it is worth one try at once. */
        private var proven = false
        private var retryAt = 0L
        private val backoff = Backoff()
        /** The pairing the connections and transfers belong to. */
        private var current: String? = null
        /** A pairing the PC no longer knows: left alone until there is another. */
        private var refused: String? = null
        private var shown: SyncStatus? = null
        /** Read by the waiting thread: any answer then means "look again". */
        @Volatile private var pcOff = false

        /** Item id to the number of times its transfer has lost the connection. */
        private val downloads = LinkedHashMap<String, Int>()
        private val uploads = LinkedHashSet<String>()
        /** Downloads that the PC started by sending. */
        private val offered = LinkedHashSet<String>()
        /** Sent files given up here, which the PC has still to hear of. */
        private val refusing = LinkedHashSet<String>()
        private val sent = HashMap<String, Long>()

        /** The connections for files. */
        private var down: FilesLane? = null
        private var up: FilesLane? = null
        /** This PC is too old for them. */
        private var pieces = false
        private var laneRetryAt = 0L
        private val laneBackoff = Backoff()
        /** One has broken since anything was carried or looked at anew. */
        private var laneTried = false
        private var record = ""
        /** When each transfer that goes piece by piece began, and how far it is. */
        private val paces = HashMap<String, Pace>()

        private val transferring get() = downloads.isNotEmpty() || uploads.isNotEmpty()

        fun work() {
            while (!run.stopped) {
                try {
                    turn()
                } catch (e: InterruptedException) {
                    break
                } catch (e: Exception) {
                    // Never crash the app over one round; try again later.
                    runCatching {
                        failed("unreachable")
                        Thread.sleep(PAUSE_MS)
                    }
                }
            }
            disconnect()
        }

        private fun turn() {
            while (true) take(run.events.poll() ?: break)
            if (run.stopped) return
            if (check && !allowed()) {
                sleep(null)
                return
            }
            if (work == null) {
                val now = clock()
                if (now < retryAt) sleep(retryAt - now) else connect()
                return
            }
            when {
                needSync -> sync()
                refusing.isNotEmpty() -> refuseStep()
                !transferring -> sleep(null)
                !pieces -> lanes()
                downloads.isNotEmpty() -> downloadStep()
                else -> uploadStep()
            }
        }

        private fun sleep(millis: Long?) {
            val event = if (millis == null) run.events.take() else run.events.poll(millis, TimeUnit.MILLISECONDS)
            event?.let(::take)
        }

        /** Everything that is to be carried is on its way; then there is nothing to do here. */
        private fun lanes() {
            val wait = laneRetryAt - clock()
            if (wait > 0) return sleep(wait)
            val pairing = host.pairing() ?: return sleep(null)
            downloads.keys.forEach { id -> down = carry(down, false, id, pairing) }
            uploads.forEach { id -> up = carry(up, true, id, pairing) }
            if (!run.carries(listOfNotNull(down, up))) return disconnect()
            sleep(null)
        }

        private fun carry(lane: FilesLane?, up: Boolean, id: String, pairing: Pairing): FilesLane {
            if (lane != null && lane.add(id)) return lane
            return FilesLane(store, up, incoming, pairing, record, if (up) upTurn else downTurn, ears).apply { add(id) }
        }

        private val ears = object : LaneEars {
            override fun moved(lane: FilesLane, moved: List<Carried>) = run.events.put(Event.OnLane(lane, moved))
            override fun lost(lane: FilesLane, code: String) = run.events.put(Event.LaneEnded(lane, code))
            override fun old(lane: FilesLane) = run.events.put(Event.LaneEnded(lane, null))
        }

        private fun carried(moved: List<Carried>, up: Boolean) {
            // It works: the next time it breaks is worth a try at once.
            laneBackoff.reset()
            moved.forEach { one ->
                one.note?.let(host::note)
                if (up) {
                    if (one.step.state != "going" && uploads.remove(one.id)) uploaded(one.id)
                } else if (one.id in downloads) {
                    downloads[one.id] = 0
                    arrived(one.id, one.step)
                }
            }
        }

        private fun laneEnded(lane: FilesLane, code: String?) {
            if (lane === down) down = null else up = null
            when (code) {
                null -> pieces = true
                "not_paired", "protocol" -> failed(code)
                else -> {
                    laneRetryAt = clock() + if (laneTried) laneBackoff.next() else 0
                    laneTried = true
                    if (lane.up) uploads.clear() else lost(code)
                }
            }
        }

        /** Look at the conditions; `false` (and disconnected) when the PC is not to be reached. */
        private fun allowed(): Boolean {
            val now = host.conditions()
            val pairing = host.pairing()
            if (pairing?.stamp != current) {
                if (current != null) {
                    disconnect()
                    // Another PC: nothing asked of the old one goes on.
                    dropTransfers()
                    offered.toList().forEach { id ->
                        downloads.remove(id)
                        host.receiving(id, null)
                    }
                    offered.clear()
                    refusing.clear()
                    restart()
                }
                current = pairing?.stamp
            }
            val paired = now.paired && pairing != null && pairing.stamp != refused
            val idle = idleStatus(now.copy(paired = paired), transferring)
            if (idle != null) {
                disconnect()
                dropTransfers()
                show(idle)
                // Looked at again with the next event.
                return false
            }
            check = false
            return true
        }

        private fun take(event: Event) {
            // What still waits when the run is over is of no account.
            if (run.stopped) return
            when (event) {
                Event.Changed -> {
                    needSync = true
                    toSend = true
                }
                Event.Poke -> {
                    restart()
                    needSync = true
                }
                Event.Moved -> {
                    disconnect()
                    restart()
                    needSync = true
                }
                Event.Stop -> Unit
                is Event.Want -> {
                    downloads[event.id] = 0
                    restart()
                }
                is Event.Cancel -> {
                    downloads.remove(event.id)
                    down?.remove(event.id)
                    paces.remove(event.id)
                    if (offered.remove(event.id)) {
                        // The core tells the PC and drops what had arrived.
                        refusing.add(event.id)
                        host.receiving(event.id, null)
                    } else {
                        store.cancelDownload(event.id, File(incoming, event.id))
                        host.transfer(event.id, null)
                    }
                    check = true
                }
                is Event.Heard -> if (event.generation == generation) heard(event.news)
                // What one says that is given up already counts for nothing.
                is Event.OnLane -> when (event.lane) {
                    down -> carried(event.moved, false)
                    up -> carried(event.moved, true)
                }
                is Event.LaneEnded -> if (event.lane === down || event.lane === up) laneEnded(event.lane, event.code)
                is Event.Broken -> if (event.generation == generation) {
                    if (event.code == "off") show(SyncStatus.OffOnPc) else failed(event.code)
                }
            }
        }

        /** Try again without waiting. */
        private fun restart() {
            check = true
            retryAt = 0
            backoff.reset()
            laneRetryAt = 0
            laneBackoff.reset()
            laneTried = false
        }

        private fun heard(news: News) {
            if (news.changes) needSync = true
            news.offered.filterNot { it in refusing || it in offered }.forEach { id ->
                offered.add(id)
                if (id !in downloads) {
                    downloads[id] = 0
                    // Also when this phone had it before: the person sent it again.
                    store.fetchAgain(id)
                }
                // The item itself comes with the next sync, which goes first.
                needSync = true
                progress(id, Transfer(0, 0))
            }
            news.wanted.forEach { id ->
                val last = sent[id]
                if (last == null || clock() - last > RESEND_AFTER_MS) uploads.add(id)
            }
        }

        private fun connect() {
            val pairing = host.pairing()
            if (pairing == null) {
                check = true
                return
            }
            show(SyncStatus.Connecting)
            // One after the other, each proving itself with a request before the next.
            val first = store.connect(pairing.identity, pairing.record, pairing.link)
            if (first !is Reply.Ok) return failed((first as Reply.Failed).code, pairing)
            if (!run.opened(first.value.handle)) return store.disconnect(first.value.handle)
            val second = store.connect(pairing.identity, first.value.record, pairing.link)
            if (second !is Reply.Ok) {
                store.disconnect(first.value.handle)
                return failed((second as Reply.Failed).code, pairing)
            }
            if (!run.opened(second.value.handle)) {
                store.disconnect(second.value.handle)
                return store.disconnect(first.value.handle)
            }
            listen = first.value.handle
            work = second.value.handle
            record = second.value.record
            pieces = false
            host.connected(pairing, second.value.record)
            needSync = true
            proven = false
            startWaiter(first.value.handle)
        }

        private fun failed(code: String, pairing: Pairing? = null) {
            val atOnce = proven && code == "unreachable"
            disconnect()
            // Shut from outside: that says nothing of the PC.
            if (run.stopped) return
            if (code == "not_paired") {
                refused = (pairing ?: host.pairing())?.stamp
                check = true
            }
            show(statusFor(code))
            // Away from home, and unreachable for a while: ask far less often.
            retryAt = if (atOnce) 0 else clock() + backoff.next() * if (host.metered()) METERED_SLOWDOWN else 1
            // The PC asks again for what it still wants.
            uploads.clear()
            lost(code)
        }

        /**
         * A connection that carried the downloads is gone. A file the PC sent goes on from where
         * it stopped, however often that happens.
         */
        private fun lost(code: String) {
            downloads.keys.filterNot { it in offered && code == "unreachable" }.forEach { id ->
                val lost = downloads.getValue(id) + 1
                if (lost >= TRANSFER_TRIES || code != "unreachable") fail(id) else downloads[id] = lost
            }
        }

        private fun disconnect() {
            generation++
            listOfNotNull(down, up).forEach(FilesLane::close)
            down = null
            up = null
            permit.release()
            waiter?.interrupt()
            waiter = null
            listOfNotNull(work, listen).forEach(store::disconnect)
            run.closed()
            work = null
            listen = null
            proven = false
        }

        private fun show(status: SyncStatus) {
            // What is over has nothing to say: another run may have begun.
            if (status == shown || run.stopped) return
            shown = status
            pcOff = status == SyncStatus.OffOnPc
            host.status(status)
        }

        private fun sync() {
            val handle = work ?: return
            needSync = false
            when (val answer = store.sync(handle, host.metered())) {
                is Reply.Ok -> {
                    proven = true
                    if (toSend) {
                        toSend = false
                        host.sent()
                    }
                    backoff.reset()
                    show(SyncStatus.Synced)
                    if (answer.value.changed > 0) host.changed()
                    answer.value.newest?.let(host::newest)
                    permit.release()
                }
                is Reply.Failed -> if (answer.code == "off") {
                    // The connection stays: the waiting one hears when it is switched on.
                    show(SyncStatus.OffOnPc)
                    permit.release()
                } else {
                    needSync = true
                    failed(answer.code)
                }
            }
        }

        private fun downloadStep() {
            val handle = work ?: return
            val id = downloads.keys.first()
            // A folder for each item: two files of one name never get the same path. And
            // the size the PC states is not trusted to say how much room this takes.
            val into = File(incoming, id).apply { mkdirs() }
            if (into.usableSpace < CaptureLimits.SPARE_BYTES) return fail(id)
            when (val answer = store.download(handle, id, into)) {
                is Reply.Ok -> {
                    pace(id, answer.value, "from the PC")
                    arrived(id, answer.value)
                }
                is Reply.Failed -> when (answer.code) {
                    "unreachable", "not_paired", "protocol" -> failed(answer.code)
                    else -> fail(id)
                }
            }
        }

        private fun arrived(id: String, step: Step) {
            when (step.state) {
                "going" -> progress(id, Transfer(step.done, step.total))
                "done" -> {
                    downloads.remove(id)
                    offered.remove(id)
                    host.downloaded(id)
                    host.changed()
                    check = true
                }
                // Stopped at the PC.
                "cancelled" -> {
                    downloads.remove(id)
                    if (offered.remove(id)) host.receiving(id, null) else host.transfer(id, null)
                    check = true
                }
                else -> fail(id)
            }
        }

        /** One line for the log about a transfer that went piece by piece. */
        private fun pace(id: String, step: Step, way: String) {
            if (step.state == "going") {
                paces.getOrPut(id) { Pace(clock(), step.done) }.done = step.done
            } else {
                paces.remove(id)?.takeIf { step.state == "done" }?.let { host.note(it.line(way, clock())) }
            }
        }

        private fun uploaded(id: String) {
            sent[id] = clock()
            check = true
        }

        private fun uploadStep() {
            val handle = work ?: return
            val id = uploads.first()
            when (val answer = store.upload(handle, id)) {
                is Reply.Ok -> {
                    pace(id, answer.value, "to the PC")
                    if (answer.value.state != "going") {
                        uploads.remove(id)
                        uploaded(id)
                    }
                }
                is Reply.Failed -> when (answer.code) {
                    "unreachable", "not_paired", "protocol" -> failed(answer.code)
                    else -> {
                        uploads.remove(id)
                        uploaded(id)
                    }
                }
            }
        }

        /** How far it is. Once the run is over nobody would take the notice away again. */
        private fun progress(id: String, transfer: Transfer) {
            if (run.stopped) return
            if (id in offered) host.receiving(id, transfer) else host.transfer(id, transfer)
        }

        private fun refuseStep() {
            val handle = work ?: return
            val id = refusing.first()
            val answer = store.refuseOffer(handle, id, File(incoming, id))
            if (answer is Reply.Failed && answer.code in setOf("unreachable", "not_paired", "protocol")) {
                failed(answer.code)
            } else {
                refusing.remove(id)
                check = true
            }
        }

        /** What has arrived stays, so that trying again goes on from there. */
        private fun fail(id: String) {
            downloads.remove(id)
            progress(id, Transfer(0, 0, failed = true))
            if (offered.remove(id)) refusing.add(id)
            check = true
        }

        /** Files the PC sent wait for the network to come back; the rest are given up. */
        private fun dropTransfers() {
            downloads.keys.filterNot { it in offered }.forEach(::fail)
            uploads.clear()
        }

        private fun startWaiter(handle: Long) {
            val mine = ++generation
            val next = Semaphore(0)
            permit = next
            waiter = thread(name = "tether-clip-wait", isDaemon = true) {
                runCatching { wait(handle, mine, next) }
            }
        }

        private fun wait(handle: Long, mine: Int, next: Semaphore) {
            var off = false
            while (mine == generation && !run.stopped) {
                val answer = store.await(handle, WAIT_SECONDS)
                if (mine != generation || run.stopped) return
                when (answer) {
                    is Reply.Ok -> if (answer.value.changes || off || pcOff) {
                        off = false
                        next.drainPermits()
                        run.events.put(Event.Heard(mine, answer.value.copy(changes = true)))
                        // Not again before the news has been taken in.
                        next.acquire()
                    } else if (answer.value.wanted.isNotEmpty() || answer.value.offered.isNotEmpty()) {
                        run.events.put(Event.Heard(mine, answer.value))
                        // The PC answers at once while it still wants something; what it sends
                        // it says once, and more of that may follow right away.
                        if (answer.value.wanted.isNotEmpty()) Thread.sleep(PAUSE_MS)
                    }
                    is Reply.Failed -> {
                        run.events.put(Event.Broken(mine, answer.code))
                        if (answer.code != "off") return
                        off = true
                        Thread.sleep(PAUSE_MS)
                    }
                }
            }
        }
    }

    /** A transfer that goes piece by piece: when it began, and the bytes it had then and has now. */
    private class Pace(private val began: Long, private val from: Long, var done: Long = from) {
        fun line(way: String, now: Long): String {
            val seconds = (now - began).coerceAtLeast(1) / 1000.0
            val mb = (done - from) / 1e6
            return String.format(
                Locale.ROOT, "files: %s, %.1f MB in %.2f s, %.1f MB/s, piece by piece", way, mb, seconds, mb / seconds,
            )
        }
    }

    private companion object {
        const val WAIT_SECONDS = 55
        const val METERED_SLOWDOWN = 5
        const val PAUSE_MS = 2_000L
        const val TRANSFER_TRIES = 3
        const val RESEND_AFTER_MS = 10_000L
    }
}
