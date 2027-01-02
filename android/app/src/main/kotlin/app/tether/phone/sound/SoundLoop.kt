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

    /** The picture of the song, once the PC has asked for it. */
    fun picture(handle: Long, jpeg: ByteArray): Answer<Unit> = Answer.Ok(Unit)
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
                media.song?.let { put("song", it.toJson()) }
            }.toString(),
        ),
    )

    override fun wait(handle: Long, secs: Int) = Answers.media(link.mediaWait(handle, secs))
    override fun picture(handle: Long, jpeg: ByteArray) = Answers.done(link.phonePicture(handle, jpeg))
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
    /** What plays, for a person who lets the PC show it. Listened to only while the PC is there. */
    private val songs: SongDevice = NoSong,
) {
    private class Run {
        @Volatile var stopped = false
        /** This PC has said it takes reports. */
        @Volatile var able = false
        @Volatile var stamp: String? = null
        /** The connection a wait is held on. */
        @Volatile var held: Long? = null
        /** And the one that reports go over. */
        @Volatile var telling: Long? = null
        val poked = Semaphore(0)
        val changed = Semaphore(0)
        private var told: PhoneMedia? = null
        private var toldAt = 0L
        /** The PC has asked for the picture of the song. */
        @Volatile var wanted = false

        @Synchronized
        fun tell(now: PhoneMedia) {
            told = now
            toldAt = System.nanoTime()
        }

        /** Whether the PC has to hear of it: it counts the time of a song by itself. */
        @Synchronized
        fun isNews(now: PhoneMedia): Boolean {
            val old = told ?: return true
            return old.copy(song = null) != now.copy(song = null) ||
                isNews(old.song, (System.nanoTime() - toldAt) / 1_000_000, now.song)
        }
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
        listOfNotNull(old.held, old.telling).forEach { runCatching { port.cut(it) } }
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

    /** The person let the PC show the song, or no longer. */
    @Synchronized
    fun songChanged() {
        run?.changed?.release()
    }

    private fun read(mine: Run): PhoneMedia {
        songs.watch(mine) { mine.changed.release() }
        return device.read().copy(song = songs.read())
    }

    private fun waiting(mine: Run) {
        var handle: Long? = null
        var failures = 0

        fun close() {
            handle?.let { runCatching { port.close(it) } }
            handle = null
            mine.held = null
            mine.able = false
            songs.stopWatching(mine)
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
                    val now = read(mine)
                    when (val said = port.report(opened, now)) {
                        is Answer.Ok -> {
                            mine.tell(now)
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
                        answer.value.take(MOST_ACTIONS).forEach {
                            if (it == MediaAction.SongPicture) mine.wanted = true else device.apply(it)
                        }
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
            mine.telling = null
        }

        fun send(what: (Long) -> Answer<Unit>): Boolean {
            val to = target() ?: return false
            // A connection that has sat idle may be dead: one more try on a new one.
            repeat(2) {
                if (mine.stopped) return false
                val on = handle ?: (port.open(to.identity, to.record) as? Answer.Ok)?.value?.handle
                    ?.also {
                        handle = it
                        // Before the next look at `stopped`, as above.
                        mine.telling = it
                    } ?: return false
                if (mine.stopped) return false
                if (what(on) is Answer.Ok) return true
                close()
            }
            return false
        }

        fun tellIfNew() {
            if (!mine.able || mine.stopped || !allowed() || stamp() != mine.stamp) return
            val now = read(mine)
            if (mine.isNews(now) && send { port.report(it, now) }) mine.tell(now)
            if (mine.wanted) {
                mine.wanted = false
                // Of the song just told: the PC takes no other.
                songs.picture()?.let { jpeg -> send { port.picture(it, jpeg) } }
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
