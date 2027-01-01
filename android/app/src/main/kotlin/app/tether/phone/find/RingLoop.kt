package app.tether.phone.find

import app.tether.phone.clip.Backoff
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.DownloadAnswers
import app.tether.phone.link.Link
import app.tether.phone.link.LinkCode
import app.tether.phone.link.News
import app.tether.phone.link.Opened
import app.tether.phone.link.Woken
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/** The connection that only waits to be called. Every call blocks. */
interface RingPort {
    fun open(identity: ByteArray, record: String): Answer<Opened>
    fun wait(handle: Long, secs: Int, seen: Long): Answer<Long?>

    /** As [wait], answered also when the PC's phone-audio pause is no longer [paused]. */
    fun waitWatching(handle: Long, secs: Int, seen: Long, paused: Boolean): Answer<Woken> =
        when (val answer = wait(handle, secs, seen)) {
            is Answer.Ok -> Answer.Ok(Woken(answer.value, paused))
            is Answer.Error -> answer
        }

    /** The PC of this connection knows about downloads: only then [waitNews] is asked. */
    fun hasDownloads(handle: Long): Answer<Boolean> = Answer.Ok(false)

    /** As [waitWatching], answered also when a download has finished. [paused] `null`: the PC need not watch it. */
    fun waitNews(handle: Long, secs: Int, seen: Long, paused: Boolean?, mark: Long): Answer<News> =
        Answer.Error(LinkCode.Unavailable)

    fun close(handle: Long)

    /** Shut a connection that a [wait] may be blocked on. */
    fun cut(handle: Long)
}

class LinkRingPort(private val link: Link) : RingPort {
    override fun open(identity: ByteArray, record: String) = Answers.open(link.open(identity, record))
    override fun wait(handle: Long, secs: Int, seen: Long) = Answers.ring(link.waitRing(handle, secs, seen))
    override fun waitWatching(handle: Long, secs: Int, seen: Long, paused: Boolean) =
        Answers.woken(link.waitWatching(handle, secs, seen, paused))
    override fun hasDownloads(handle: Long) = when (val state = Answers.state(link.state(handle))) {
        is Answer.Ok -> Answer.Ok(state.value.downloads != null)
        is Answer.Error -> state
    }
    override fun waitNews(handle: Long, secs: Int, seen: Long, paused: Boolean?, mark: Long) =
        DownloadAnswers.news(link.waitNews(handle, secs, seen, paused?.let { if (it) 1 else 0 } ?: -1, mark))
    override fun close(handle: Long) = link.close(handle)
    override fun cut(handle: Long) = link.cut(handle)
}

/** The paired PC, when it may be called now. */
class RingTarget(val identity: ByteArray, val record: String) {
    override fun toString() = "RingTarget"
}

/**
 * While sync is on: hold one more connection to the PC and ask to be told when it is
 * looking for this phone. It costs next to nothing: one thread blocked in one read,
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
    /** The person wants to hear of finished downloads, and the PC was last known to have some. */
    private val news: () -> Boolean = { false },
    /** So many downloads have finished. */
    private val finished: (Int) -> Unit = {},
) {
    private class Run {
        @Volatile var stopped = false
        @Volatile var stamp: String? = null
        /** The connection it waits on. */
        @Volatile var held: Long? = null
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
        // The PC would answer only after two minutes, and until then count this phone as there.
        old.held?.let { runCatching { port.cut(it) } }
    }

    /**
     * Start over on a new connection, when the old one is dead or for another PC. An
     * answer that was on its way is thrown away.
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
        var handle: Long? = null
        var failures = 0
        // The pause as this phone knows it, and the last the PC said of it over this wait.
        var known: Boolean? = null
        var told: Boolean? = null
        // Whether the PC of this connection has downloads; `null`: not asked.
        var downloads: Boolean? = null
        // The last wait for news brought nothing, and at once: the next one is a plain wait.
        var plain = false

        fun close() {
            handle?.let { runCatching { port.close(it) } }
            handle = null
            mine.held = null
            downloads = null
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
                val open = handle ?: when (val opened = port.open(to.identity, to.record)) {
                    is Answer.Ok -> opened.value.handle.also { handle = it }
                    is Answer.Error -> {
                        pause(opened.code)
                        continue
                    }
                }
                // Before the next look at `stopped`, so that [stop] either cuts this or is seen.
                mine.held = open
                if (mine.stopped) break
                val asked = System.nanoTime()
                val now = pause()
                if (now != known) {
                    known = now
                    told = now
                }
                val watched = told
                val wanted = news()
                // What finishes while nobody wants to hear of it is not told later.
                if (!wanted) mark = null
                if (wanted && downloads == null) {
                    when (val has = port.hasDownloads(open)) {
                        is Answer.Ok -> downloads = has.value
                        is Answer.Error -> {
                            close()
                            pause(has.code)
                            continue
                        }
                    }
                }
                var idle = false
                val answer = if (wanted && downloads == true && !plain) {
                    val last = mark?.takeIf { it.stamp == pairing }?.mark ?: 0
                    when (val said = port.waitNews(open, WAIT_SECONDS, seen(), watched, last)) {
                        is Answer.Ok -> {
                            // Under the lock: one that was stopped leaves no mark behind.
                            val done = synchronized(this) {
                                if (mine.stopped) null else said.value.downloads?.also { mark = Mark(pairing, it.mark) }
                            }
                            if (mine.stopped) break
                            if (done != null && done.count > 0) finished(done.count)
                            idle = said.value.downloads == null && said.value.woken.ring == null
                            Answer.Ok(said.value.woken)
                        }
                        is Answer.Error -> said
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
                        if (mine.stopped) break
                        if (number != null) ring(number)
                        if (watched != null && answer.value.paused != watched) {
                            // What the PC said is what it is waited against from now on.
                            told = answer.value.paused
                            pauseChanged()
                        }
                        // A PC that answers at once, whatever it says, is not asked in a loop.
                        val soon = System.nanoTime() - asked < soonMs * 1_000_000
                        plain = idle && soon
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
