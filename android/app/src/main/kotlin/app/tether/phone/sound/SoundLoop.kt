package app.tether.phone.sound

import app.tether.phone.clip.Backoff
import app.tether.phone.find.RingTarget
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.Link
import app.tether.phone.link.LinkCode
import app.tether.phone.link.Opened
import java.util.concurrent.Semaphore
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/** The requests of docs/phone-sound.md. Every call blocks. */
interface SoundPort {
    fun open(identity: ByteArray, record: String): Answer<Opened>

    /** Whether this PC takes these requests at all; an older one drops the link over them. */
    fun supported(handle: Long): Answer<Boolean>
    fun report(handle: Long, media: PhoneMedia): Answer<Unit>
    fun wait(handle: Long, secs: Int): Answer<List<MediaAction>>
    fun close(handle: Long)

    /** Shut a connection that a [wait] may be blocked on. */
    fun cut(handle: Long)
}

class LinkSoundPort(private val link: Link) : SoundPort {
    override fun open(identity: ByteArray, record: String) = Answers.open(link.open(identity, record))
    override fun supported(handle: Long) = Answers.phoneSound(link.state(handle))

    override fun report(handle: Long, media: PhoneMedia) = Answers.done(
        link.mediaReport(
            handle,
            buildJsonObject {
                put("volume", media.volume)
                put("muted", media.muted)
                put("playing", media.playing)
                media.battery?.let { percent ->
                    putJsonObject("battery") {
                        put("percent", percent)
                        put("charging", media.charging)
                    }
                }
            }.toString(),
        ),
    )

    override fun wait(handle: Long, secs: Int) = Answers.media(link.mediaWait(handle, secs))
    override fun close(handle: Long) = link.close(handle)
    override fun cut(handle: Long) = link.cut(handle)
}

/**
 * While sync is on and the switch allows it: one connection waits for what the PC asks,
 * and another, opened only when needed, tells it what changed. Nothing is polled.
 */
class SoundLoop(
    private val port: SoundPort,
    private val device: SoundDevice,
    /** `null`: not paired, no network, or on mobile data with the screen off. */
    private val target: () -> RingTarget?,
    /** Changes with every new pairing; `null` without one. */
    private val stamp: () -> String?,
    /** The switch in settings, read again before anything is done. */
    private val allowed: () -> Boolean,
    private val pauses: LongArray = Backoff.STEPS_MS,
    private val soonMs: Long = SOON_MS,
    private val joinMs: Long = JOIN_MS,
    private val settleMs: Long = SETTLE_MS,
) {
    private class Run {
        @Volatile var stopped = false
        /** This PC has said it takes reports. */
        @Volatile var able = false
        @Volatile var stamp: String? = null
        /** The connection a wait is held on. */
        @Volatile var held: Long? = null
        val poked = Semaphore(0)
        val changed = Semaphore(0)
        var told: PhoneMedia? = null
    }

    private var run: Run? = null

    @Synchronized
    fun start() {
        if (run != null || !allowed()) return
        val next = Run()
        run = next
        device.watch { next.changed.release() }
        thread(name = "tether-sound-wait", isDaemon = true) { waiting(next) }
        thread(name = "tether-sound-report", isDaemon = true) { reporting(next) }
    }

    @Synchronized
    fun stop() {
        val old = run ?: return
        run = null
        old.stopped = true
        old.poked.release()
        old.changed.release()
        device.stopWatching()
        // Said to the PC by hanging up, so that it stops offering the controls.
        old.held?.let { runCatching { port.cut(it) } }
    }

    /** Start over, if running: the connection is dead, or for another PC. */
    @Synchronized
    fun restart() {
        if (run == null) return
        stop()
        start()
    }

    fun pairingChanged() {
        val now = stamp()
        synchronized(this) {
            if (run != null && run?.stamp != now) restart()
        }
    }

    /** Conditions may have changed: look again without waiting out a pause. */
    @Synchronized
    fun poke() {
        run?.poked?.release()
    }

    private fun waiting(mine: Run) {
        var handle: Long? = null
        var failures = 0

        fun close() {
            handle?.let { runCatching { port.close(it) } }
            handle = null
            mine.held = null
            mine.able = false
        }

        fun pause(code: LinkCode?) {
            val millis = if (code == LinkCode.NotPaired || code == LinkCode.Unavailable || code == LinkCode.Protocol) {
                pauses.last()
            } else {
                pauses[failures.coerceAtMost(pauses.lastIndex)].also { failures++ }
            }
            mine.poked.tryAcquire(millis, TimeUnit.MILLISECONDS)
        }

        /** A new connection: does the PC take this, and if so what is playing now. */
        fun open(to: RingTarget): Long? {
            val opened = when (val answer = port.open(to.identity, to.record)) {
                is Answer.Ok -> answer.value.handle
                is Answer.Error -> return null.also { pause(answer.code) }
            }
            handle = opened
            // Before the next look at `stopped`, so that [stop] either cuts this or is seen.
            mine.held = opened
            return when (val able = port.supported(opened)) {
                is Answer.Error -> null.also {
                    close()
                    pause(able.code)
                }
                is Answer.Ok -> if (!able.value) {
                    close()
                    pause(LinkCode.Unavailable)
                    null
                } else {
                    val now = device.read()
                    when (val said = port.report(opened, now)) {
                        is Answer.Ok -> {
                            synchronized(mine) { mine.told = now }
                            mine.able = true
                            opened
                        }
                        is Answer.Error -> null.also {
                            close()
                            pause(said.code)
                        }
                    }
                }
            }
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
                val on = handle ?: open(to) ?: continue
                if (mine.stopped) break
                val asked = System.nanoTime()
                when (val answer = port.wait(on, WAIT_SECONDS)) {
                    is Answer.Ok -> {
                        failures = 0
                        // Stopped or switched off while waiting: nothing of it is done.
                        if (mine.stopped || !allowed()) break
                        // Nor is anything from a PC the phone is no longer paired with.
                        if (stamp() != mine.stamp) continue
                        answer.value.take(MOST_ACTIONS).forEach(device::apply)
                        if (answer.value.isNotEmpty()) mine.changed.release()
                        // A PC that answers at once with nothing is not asked in a loop.
                        if (answer.value.isEmpty() && System.nanoTime() - asked < soonMs * 1_000_000) {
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

    private fun reporting(mine: Run) {
        var handle: Long? = null

        fun close() {
            handle?.let { runCatching { port.close(it) } }
            handle = null
        }

        fun tellIfNew() {
            if (!mine.able || mine.stopped || !allowed() || stamp() != mine.stamp) return
            val now = device.read()
            if (synchronized(mine) { mine.told } == now) return
            val to = target() ?: return
            // A connection that has sat idle may be dead: one more try on a new one.
            repeat(2) {
                val on = handle ?: (port.open(to.identity, to.record) as? Answer.Ok)?.value?.handle
                    ?.also { handle = it } ?: return
                if (port.report(on, now) is Answer.Ok) {
                    synchronized(mine) { mine.told = now }
                    return
                }
                close()
            }
        }

        while (!mine.stopped) {
            try {
                mine.changed.acquire()
                do {
                    // Quick changes, a dragged volume slider, go as one.
                    Thread.sleep(joinMs)
                    mine.changed.drainPermits()
                    tellIfNew()
                } while (!mine.stopped && mine.changed.tryAcquire(settleMs, TimeUnit.MILLISECONDS))
                // "Playing" can lag behind the pause that ended it: one more look.
                tellIfNew()
            } catch (e: InterruptedException) {
                break
            } catch (e: Exception) {
                close()
            }
        }
        close()
    }

    private companion object {
        /** The longest the PC will hold an answer. */
        const val WAIT_SECONDS = 120
        const val SOON_MS = 1_000L
        /** No more than about five reports a second. */
        const val JOIN_MS = 200L
        const val SETTLE_MS = 1_000L
        /** More in one answer than any person presses. */
        const val MOST_ACTIONS = 16
    }
}
