package app.tether.phone.input.pad

import android.os.Process
import java.util.concurrent.TimeUnit
import java.util.concurrent.locks.ReentrantLock
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Why the PC gives no controller. */
enum class PadNo {
    NoDriver, DriverOff, DriverOld, Taken, NotAllowed, Failed,

    /** This phone was removed on the PC: the page has nothing to say, but Home. */
    Forgotten,
}

sealed interface PadOpened {
    data class Ok(val handle: Long) : PadOpened
    data class No(val why: PadNo) : PadOpened

    /** The PC was not reached: worth another try. */
    data object Lost : PadOpened
}

/** The controller's own connection to the PC. [open], [close] and [cut] may block. */
interface PadPort {
    /** Connect and plug the controller in. */
    fun open(): PadOpened

    /** As `Native.padSend`: never waits for an answer. */
    fun send(handle: Long, keys: Int, sticks: Long): Long
    fun close(handle: Long)

    /** [close] for a connection that no longer answers. */
    fun cut(handle: Long)
}

data class PadLink(
    val connected: Boolean = false,
    /** It ended for this; nothing is tried any more. */
    val refused: PadNo? = null,
    val locked: Boolean = false,
)

/** What the game asks of the phone's vibration, told with every answer of the PC. */
fun interface PadRumble {
    fun ask(large: Int, small: Int)
}

/**
 * The controller on the PC, for as long as the page is seen: from the creation of this until
 * [close]. All its work is done by one thread of its own, which is gone soon after that.
 */
class PadSession(
    private val port: PadPort,
    /** Called on the session's thread. */
    private val rumble: PadRumble,
    private val clock: Clock = Clock { System.nanoTime() },
    private val hurry: () -> Unit = { Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_DISPLAY) },
    private val retries: LongArray = RETRIES,
) {
    @Suppress("PLATFORM_CLASS_MAPPED_TO_KOTLIN")
    private val lock = Object()
    private val outbox = PadOutbox()
    private var closed = false

    private val state = MutableStateFlow(PadLink())
    val ui: StateFlow<PadLink> = state.asStateFlow()

    private val thread = Thread(::work, NAME).apply {
        isDaemon = true
        start()
    }

    /** Whether everything, the closing included, is done. */
    val finished get() = !thread.isAlive

    /** The controller as it is now: the two numbers of [PadState]. */
    fun set(keys: Int, sticks: Long) {
        synchronized(lock) {
            if (closed) return
            outbox.set(keys, sticks, clock.now())
            lock.notifyAll()
        }
    }

    /** Everything is let go, also what was only just pressed: the hand has not done it, but Android. */
    fun letGo() {
        synchronized(lock) {
            if (closed) return
            outbox.letGo()
            lock.notifyAll()
        }
    }

    /** Everything is let go, and the PC takes the controller out. */
    fun close() {
        synchronized(lock) {
            closed = true
            lock.notifyAll()
        }
    }

    private fun work() {
        hurry()
        // The one before this may still wait for the PC, or be saying goodbye: that is not to end the new one.
        val until = clock.now() + BEFORE_WAITS
        var alone = false
        while (!alone && !isClosed() && clock.now() < until) alone = ONE.tryLock(50, TimeUnit.MILLISECONDS)
        try {
            var tries = 0
            /** Connections in a row that the PC ended almost at once. */
            var short = 0
            while (!isClosed()) {
                when (val opened = port.open()) {
                    is PadOpened.No -> {
                        state.value = PadLink(refused = opened.why)
                        return
                    }
                    is PadOpened.Ok -> {
                        val since = clock.now()
                        val ended = play(opened.handle)
                        val lasted = clock.now() - since
                        if (lasted > HELD) tries = 0
                        short = if (ended && lasted <= SHORT) short + 1 else 0
                        if (short == SHORTS) {
                            state.value = PadLink(refused = PadNo.Failed)
                            return
                        }
                    }
                    PadOpened.Lost -> short = 0
                }
                state.value = PadLink()
                pause(retries[minOf(tries++, retries.lastIndex)])
            }
        } finally {
            if (alone) ONE.unlock()
        }
    }

    private fun isClosed() = synchronized(lock) { closed }

    private fun pause(millis: Long) {
        val until = clock.now() + millis * MILLIS
        synchronized(lock) {
            while (!closed) {
                val left = until - clock.now()
                if (left <= 0) return
                sleep(left)
            }
        }
    }

    /** Called with [lock] held. */
    private fun sleep(nanos: Long) = lock.wait(nanos / MILLIS, (nanos % MILLIS).toInt())

    /** Until the page closes or the link ends. Whether the other side ended it. */
    private fun play(handle: Long): Boolean {
        synchronized(lock) { outbox.begin(clock.now()) }
        state.value = PadLink(connected = true)
        var connected = true
        var locked = false
        var takenAt = clock.now()
        var ended = false
        try {
            while (true) {
                var keys = 0
                var sticks = 0L
                val ending = synchronized(lock) {
                    while (!closed) {
                        val left = outbox.wait(clock.now())
                        if (left <= 0) break
                        sleep(left)
                    }
                    if (!closed) {
                        outbox.take(clock.now())
                        keys = outbox.outKeys
                        sticks = outbox.outSticks
                    }
                    closed
                }
                if (ending) {
                    // First of all: the PC may take its time.
                    rumble.ask(0, 0)
                    goodbye(handle)
                    port.close(handle)
                    return false
                }
                val answer = port.send(handle, keys, sticks)
                ended = answer < 0
                if (ended) break
                val now = clock.now()
                if (PadAnswer.notSent(answer)) {
                    synchronized(lock) { outbox.notSent() }
                    if (now - takenAt > GIVE_UP) break
                } else {
                    takenAt = now
                }
                val flows = now - takenAt < STUCK
                // Nobody plays on a locked PC. And closed meanwhile, nothing is to start.
                val shakes = flows && !PadAnswer.locked(answer)
                if (!isClosed()) rumble.ask(if (shakes) PadAnswer.large(answer) else 0, if (shakes) PadAnswer.small(answer) else 0)
                if (flows != connected || PadAnswer.locked(answer) != locked) {
                    connected = flows
                    locked = PadAnswer.locked(answer)
                    state.value = PadLink(connected, locked = locked && connected)
                }
            }
            rumble.ask(0, 0)
            port.cut(handle)
        } finally {
            rumble.ask(0, 0)
        }
        return ended
    }

    /**
     * "The page is closed", said until the PC hangs up: a connection that ends with something
     * unread on this side may take its last message with it, and the controller would stay in.
     * A link that takes nothing just now is given a moment.
     */
    private fun goodbye(handle: Long) {
        val until = clock.now() + GOODBYE_WAITS
        var said = 0
        while (said < GOODBYES) {
            val answer = port.send(handle, padKeys(PadButton.LEAVE, 0, 0), 0)
            if (answer < 0) return
            if (!PadAnswer.notSent(answer)) said++ else if (clock.now() > until) return
            Thread.sleep(GOODBYE_EVERY)
        }
    }

    companion object {
        const val NAME = "tether-gamepad"
        private const val MILLIS = 1_000_000L

        /** How long after the link was lost it is tried again, in milliseconds; from then on always the last. */
        val RETRIES = longArrayOf(300, 1_000, 2_000, 3_000)

        /** A link that held this long starts with the first of them again. */
        private const val HELD = 3_000 * MILLIS

        /**
         * So many in a row that the PC ended within this time, and it is not tried any more: something
         * is wrong with the driver, and the game would see a controller come and go for ever.
         */
        private const val SHORTS = 3
        private const val SHORT = 5_000 * MILLIS

        /** The PC takes nothing: by then it has let go of everything, and the page says "connecting"... */
        const val STUCK = 500 * MILLIS
        /** ...and by then a new connection is quicker. */
        const val GIVE_UP = 2_000 * MILLIS

        private const val GOODBYES = 5
        private const val GOODBYE_EVERY = 20L
        private const val GOODBYE_WAITS = 500 * MILLIS
        /** Longer than the PC is given to plug the controller in. */
        private const val BEFORE_WAITS = 10_000 * MILLIS
        private val ONE = ReentrantLock()
    }
}
