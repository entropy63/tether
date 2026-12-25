package app.tether.phone.link

import app.tether.phone.data.PcStore
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** The connection the mixer's list is asked for on. Every call blocks. */
interface MixerPort {
    fun open(): Answer<Long>
    fun wait(handle: Long, secs: Int, seen: Long): Answer<Mixer?>

    /** Shut the connection, even under a [wait]. */
    fun cut(handle: Long)
}

class LinkMixerPort(
    private val link: Link,
    private val store: PcStore,
    private val network: Network,
    private val localNetworkAllowed: () -> Boolean,
) : MixerPort {
    override fun open(): Answer<Long> {
        val record = store.record()
        val identity = store.identity()
        if (record == null || identity == null || store.forgotten) return Answer.Error(LinkCode.NotPaired)
        if (!localNetworkAllowed() || !network.useWifi()) return Answer.Error(LinkCode.Unreachable)
        return when (val opened = Answers.open(link.open(identity, record))) {
            is Answer.Ok -> Answer.Ok(opened.value.handle)
            is Answer.Error -> opened
        }
    }

    override fun wait(handle: Long, secs: Int, seen: Long) = Answers.mixer(link.mixerWait(handle, secs, seen))

    override fun cut(handle: Long) = link.cut(handle)
}

data class MixerUi(
    /** `null` until the PC has sent a list. */
    val apps: List<MixerApp>? = null,
    /** Which list [apps] is. */
    val rev: Long = 0,
    /** The last try did not reach the PC; another follows. */
    val lost: Boolean = false,
)

/**
 * The PC's mixer for as long as the menu is open: from [start] to [stop] it holds a
 * connection of its own and asks to be told of each new list. Nothing before or after.
 */
class MixerFeed(
    private val port: MixerPort,
    private val pauses: LongArray = longArrayOf(1_000, 2_000, 5_000),
    /** The least time between two asks. */
    private val gapMs: Long = 100,
) {
    private val _ui = MutableStateFlow(MixerUi())
    val ui: StateFlow<MixerUi> = _ui.asStateFlow()

    @Volatile private var stopped = false
    @Volatile private var held: Long? = null
    private val wake = Semaphore(0)
    private var started = false

    @Synchronized
    fun start() {
        if (started || stopped) return
        started = true
        thread(name = "tether-mixer", isDaemon = true) { work() }
    }

    /** For good: the next opening of the menu makes a new feed. */
    fun stop() {
        stopped = true
        wake.release()
        held?.let { runCatching { port.cut(it) } }
    }

    private fun work() {
        var seen = 0L
        var failures = 0

        fun drop() {
            held?.let { runCatching { port.cut(it) } }
            held = null
        }

        fun failed() {
            drop()
            _ui.value = _ui.value.copy(lost = true)
            wake.tryAcquire(pauses[failures.coerceAtMost(pauses.lastIndex)], TimeUnit.MILLISECONDS)
            failures++
        }

        while (!stopped) {
            try {
                val on = held ?: when (val opened = port.open()) {
                    is Answer.Ok -> opened.value.also {
                        // Before the next look at `stopped`, so that [stop] either cuts this or is seen.
                        held = it
                        // A new connection: ask for the whole list.
                        seen = 0
                    }
                    is Answer.Error -> {
                        failed()
                        continue
                    }
                }
                if (stopped) break
                when (val answer = port.wait(on, WAIT_SECONDS, seen)) {
                    is Answer.Ok -> {
                        failures = 0
                        val list = answer.value
                        if (list != null) {
                            seen = list.rev
                            _ui.value = MixerUi(list.apps, list.rev)
                        }
                        wake.tryAcquire(gapMs, TimeUnit.MILLISECONDS)
                    }
                    is Answer.Error -> if (!stopped) failed()
                }
            } catch (e: InterruptedException) {
                break
            } catch (e: Exception) {
                // Never crash the app over one round.
                runCatching { failed() }
            }
        }
        drop()
    }

    private companion object {
        /** Short, as docs/phone-sound.md asks: the PC reads its apps only while asked. */
        const val WAIT_SECONDS = 10
    }
}
