package app.tether.phone.find

import app.tether.phone.clip.Backoff
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.CameraAnswers
import app.tether.phone.link.CameraCall
import app.tether.phone.link.CameraReady
import app.tether.phone.link.DownloadsMark
import app.tether.phone.link.Link
import app.tether.phone.link.LinkCode
import app.tether.phone.link.Opened
import app.tether.phone.link.Woken
import app.tether.phone.link.WokenAll
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/** The connection that only waits to be called. Every call blocks. */
interface RingPort {
    fun open(identity: ByteArray, record: String): Answer<Opened>

    /** As [open], over the home network or not at all. */
    fun openHome(identity: ByteArray, record: String): Answer<Opened> = open(identity, record)
    fun wait(handle: Long, secs: Int, seen: Long): Answer<Long?>

    /** As [wait], answered also when the PC's phone-audio pause is no longer [paused]. */
    fun waitWatching(handle: Long, secs: Int, seen: Long, paused: Boolean): Answer<Woken> =
        when (val answer = wait(handle, secs, seen)) {
            is Answer.Ok -> Answer.Ok(Woken(answer.value, paused))
            is Answer.Error -> answer
        }

    /** What the PC of this connection knows: an older one is never told of the rest. */
    fun knows(handle: Long): Answer<PcKnows> = Answer.Ok(PcKnows())

    /**
     * As [waitWatching], answered also when a download has finished since [mark], and when the PC calls for
     * the camera. What is `null` is not said, and the PC need not watch it. Only for a PC that [knows] one of them.
     */
    fun waitAll(
        handle: Long, secs: Int, seen: Long, paused: Boolean?, mark: Long?, camera: CameraReady?,
    ): Answer<WokenAll> = Answer.Error(LinkCode.Unavailable)

    /** The side of this phone that the person chose, for the PC to keep. */
    fun side(handle: Long, front: Boolean): Boolean = false

    fun close(handle: Long)

    /** [close], also from under a call that waits, and from any thread. */
    fun cut(handle: Long) = Unit
}

data class PcKnows(val downloads: Boolean = false, val camera: Boolean = false)

/** This phone as the PC's camera, as far as the wait has to do with it. Called on the thread that waits. */
interface CameraWait {
    /** `null`: nothing is said of a camera. */
    fun ready(): CameraReady?

    /** The last press of the camera's switch that the PC has not heard of, 0 for none. */
    fun pressed(): Long

    /** The PC has heard of that press, or never will. */
    fun told(press: Long)

    /** The side that was chosen while the PC could not hear of it; `null`: it knows. */
    fun side(): Boolean? = null
    fun sideTold(front: Boolean) = Unit

    /** Must not wait for anything: the PC is asked again only after this. */
    fun called(call: CameraCall)
}

class LinkRingPort(private val link: Link) : RingPort {
    override fun open(identity: ByteArray, record: String) = Answers.open(link.open(identity, record))
    override fun wait(handle: Long, secs: Int, seen: Long) = Answers.ring(link.waitRing(handle, secs, seen))
    override fun waitWatching(handle: Long, secs: Int, seen: Long, paused: Boolean) =
        Answers.woken(link.waitWatching(handle, secs, seen, paused))
    override fun openHome(identity: ByteArray, record: String) = Answers.open(link.openHome(identity, record))
    override fun knows(handle: Long) = when (val state = Answers.state(link.state(handle))) {
        is Answer.Ok -> Answer.Ok(PcKnows(state.value.downloads != null, state.value.camera != null))
        is Answer.Error -> state
    }
    override fun waitAll(handle: Long, secs: Int, seen: Long, paused: Boolean?, mark: Long?, camera: CameraReady?) =
        CameraAnswers.wokenAll(
            link.waitAll(
                handle, secs, seen,
                paused = if (paused == null) -1 else if (paused) 1 else 0,
                downloads = mark ?: -1,
                camera = camera?.run {
                    bit(on, 1) + bit(tablet, 2) + bit(photo, 4) + bit(times, 8) + bit(sound, 16) + bit(mute, 32)
                } ?: -1,
                cameraSeen = camera?.seen ?: 0,
                lenses = camera?.lenses ?: "[]",
            ),
        )
    private fun bit(set: Boolean, value: Int) = if (set) value else 0
    override fun side(handle: Long, front: Boolean) = Answers.state(link.cameraSide(handle, front)) is Answer.Ok
    override fun close(handle: Long) = link.close(handle)
    override fun cut(handle: Long) = link.cut(handle)
}

/** The paired PC, when it may be called now. */
class RingTarget(
    val identity: ByteArray,
    val record: String,
    /** Only the home network will do. */
    val home: Boolean = false,
) {
    override fun toString() = "RingTarget"
}

/**
 * While sync is on, or this phone may be the PC's camera: hold one more connection to the PC
 * and ask to be told when it calls. See [PcWait]. It costs next to nothing: one thread blocked in one read,
 * no wake lock, no polling, and after a failure longer and longer pauses.
 */
class RingLoop(
    private val port: RingPort,
    /** `null`: not paired, no network, or on mobile data with the screen off. */
    private val target: () -> RingTarget?,
    /** Changes with every new pairing; `null` without one. */
    private val stamp: () -> String?,
    private val seen: () -> Long,
    private val ring: (Long) -> Unit,
    private val pauses: LongArray = Backoff.STEPS_MS,
    private val soonMs: Long = SOON_MS,
    /** The PC's phone-audio pause as last known; `null`: the PC cannot say when it changes. */
    private val pause: () -> Boolean? = { null },
    /** The PC says the pause has changed. */
    private val pauseChanged: () -> Unit = {},
    private val camera: CameraWait? = null,
    /** The person wants to hear of finished downloads, and the PC was last known to have some. */
    private val news: () -> Boolean = { false },
    /** So many downloads have finished. */
    private val finished: (Int) -> Unit = {},
) {
    private class Run {
        @Volatile var stopped = false
        @Volatile var stamp: String? = null
        /** The connection it waits on. */
        @Volatile var handle: Long? = null
        val poked = Semaphore(0)
    }

    private var run: Run? = null

    /** The last mark of finished downloads, and the pairing it is of: a new connection goes on from there. */
    private class Mark(val stamp: String?, val mark: Long)
    @Volatile private var mark: Mark? = null

    @Synchronized
    fun start() {
        if (run != null) return
        val next = Run()
        run = next
        thread(name = "tether-ring-wait", isDaemon = true) { work(next) }
    }

    @Synchronized
    fun stop() {
        hangUp()
        // What finishes while nothing waits is not told later.
        mark = null
    }

    private fun hangUp() {
        val old = run ?: return
        run = null
        old.stopped = true
        old.poked.release()
        // So that the PC knows at once, and calls nobody over it.
        old.handle?.let { runCatching { port.cut(it) } }
    }

    /**
     * Start over on a new connection, when the old one is dead, for another PC, or because
     * what the old one said to the PC is no longer so.
     */
    @Synchronized
    fun restart() {
        if (run == null) return
        hangUp()
        start()
    }

    /** Conditions may have changed: look again without waiting out a pause. */
    @Synchronized
    fun poke() {
        run?.poked?.release()
    }

    fun pairingChanged() {
        val now = stamp()
        synchronized(this) {
            if (run != null && run?.stamp != now) restart()
        }
    }

    private fun work(mine: Run) {
        var failures = 0
        // The pause as this phone knows it, and the last the PC said of it over this wait.
        var known: Boolean? = null
        var told: Boolean? = null
        // Of the PC of this connection; `null`: not asked.
        var knows: PcKnows? = null
        // The last wait said the downloads too and was over at once, for nothing: the next one leaves them out.
        var plain = false

        fun close() {
            mine.handle?.let { runCatching { port.close(it) } }
            mine.handle = null
            knows = null
        }

        fun pause(code: LinkCode?) {
            // A PC that forgot this phone, or is too old to ring it, is left alone for long.
            val millis = if (code == LinkCode.NotPaired || code == LinkCode.Unavailable || code == LinkCode.Protocol) {
                pauses.last()
            } else {
                pauses[failures.coerceAtMost(pauses.lastIndex)].also { failures++ }
            }
            mine.poked.tryAcquire(millis, TimeUnit.MILLISECONDS)
        }

        while (!mine.stopped) {
            try {
                mine.poked.drainPermits()
                if (mine.stopped) break
                val pairing = stamp()
                if (mine.stamp != pairing) {
                    close()
                    mine.stamp = pairing
                }
                val to = target()
                if (to == null) {
                    close()
                    failures = 0
                    // Nothing to do until something changes.
                    mine.poked.acquire()
                    continue
                }
                val open = mine.handle ?: run {
                    val opened = if (to.home) port.openHome(to.identity, to.record) else port.open(to.identity, to.record)
                    when (opened) {
                        // Before the next look at `stopped`, so that [stop] either cuts this or is seen.
                        is Answer.Ok -> opened.value.handle.also { mine.handle = it }
                        is Answer.Error -> {
                            pause(opened.code)
                            continue
                        }
                    }
                }
                if (mine.stopped) break
                val asked = System.nanoTime()
                val now = pause()
                if (now != known) {
                    known = now
                    told = now
                }
                val watched = told
                // Before what is said of it: a press in between is then told once more.
                val press = camera?.pressed() ?: 0
                val ready = camera?.ready()
                val wanted = news()
                // What finishes while nobody wants to hear of it is not told later.
                if (!wanted) mark = null
                if ((ready != null || wanted) && knows == null) {
                    when (val has = port.knows(open)) {
                        is Answer.Ok -> knows = has.value
                        is Answer.Error -> {
                            close()
                            pause(has.code)
                            continue
                        }
                    }
                }
                val hasCamera = knows?.camera == true
                // An older PC never hears of it.
                if (press != 0L && ready?.on != true && !hasCamera) camera?.told(press)
                if (hasCamera) camera?.side()?.let { if (port.side(open, it)) camera.sideTold(it) }
                if (mine.stopped) break
                // The PC takes the phone whose switch it saw go on, so it has to see it off first.
                val saying = press != 0L && ready != null && hasCamera
                val said = ready?.takeIf { hasCamera }?.let { if (saying) it.copy(on = false, seen = 0) else it }
                val last = if (wanted && knows?.downloads == true && !plain) {
                    mark?.takeIf { it.stamp == pairing }?.mark ?: 0
                } else {
                    null
                }
                var call: CameraCall? = null
                var done: DownloadsMark? = null
                val answer = if (said != null || last != null) {
                    when (val all = port.waitAll(open, if (saying) 0 else WAIT_SECONDS, seen(), watched, last, said)) {
                        is Answer.Ok -> {
                            call = all.value.camera?.takeIf { it.call != said?.seen }
                            done = all.value.downloads
                            // Here the pause is only named when it is news.
                            Answer.Ok(Woken(all.value.ring, all.value.paused ?: watched))
                        }
                        is Answer.Error -> all
                    }
                } else if (watched == null) {
                    when (val plain = port.wait(open, WAIT_SECONDS, seen())) {
                        is Answer.Ok -> Answer.Ok(Woken(plain.value, null))
                        is Answer.Error -> plain
                    }
                } else {
                    port.waitWatching(open, WAIT_SECONDS, seen(), watched)
                }
                when (answer) {
                    is Answer.Ok -> {
                        failures = 0
                        val number = answer.value.ring
                        // Under the lock: one that was stopped leaves no mark behind.
                        synchronized(this) {
                            if (!mine.stopped) done?.let { mark = Mark(pairing, it.mark) }
                        }
                        if (mine.stopped) break
                        if (number != null) ring(number)
                        done?.count?.let { if (it > 0) finished(it) }
                        if (saying) camera?.told(press)
                        call?.let { camera?.called(it) }
                        val paused = watched != null && answer.value.paused != watched
                        if (paused) {
                            // What the PC said is what it is waited against from now on.
                            told = answer.value.paused
                            pauseChanged()
                        }
                        // A PC that answers at once, whatever it says, is not asked in a loop. Only what it
                        // says of the camera is followed up at once: the call may be over again soon.
                        val soon = !saying && call == null && System.nanoTime() - asked < soonMs * 1_000_000
                        plain = soon && last != null && done == null && number == null && !paused
                        if (soon) {
                            mine.poked.tryAcquire(soonMs, TimeUnit.MILLISECONDS)
                        }
                    }
                    is Answer.Error -> {
                        close()
                        pause(answer.code)
                    }
                }
            } catch (e: InterruptedException) {
                break
            } catch (e: Exception) {
                // Never crash the app over one round.
                close()
                runCatching { pause(null) }
            }
        }
        close()
    }

    private companion object {
        /** The longest the PC will hold an answer. */
        const val WAIT_SECONDS = 120
        const val SOON_MS = 1_000L
    }
}
