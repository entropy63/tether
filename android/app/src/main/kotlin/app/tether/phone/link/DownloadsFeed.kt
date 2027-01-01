package app.tether.phone.link

import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Asks the PC about its downloads for as long as somebody looks: from [start] to [stop] it holds a connection
 * of its own and waits for news. Nothing before or after, and nothing of it is kept.
 */
abstract class DownloadsWatch<T : Any>(
    private val port: DownloadsPort,
    private val pauses: LongArray,
    private val gapMs: Long,
    /** An answer that comes at once and brings nothing is not asked for again before this is over. */
    private val soonMs: Long,
) {
    private val _ui = MutableStateFlow<T?>(null)

    /** `null` until the PC has said something, and again when it cannot be reached. */
    val ui: StateFlow<T?> = _ui.asStateFlow()

    @Volatile private var stopped = false
    @Volatile private var held: DownloadsLine? = null
    private val wake = Semaphore(0)
    private var started = false

    /** One question. [seen] is 0 on a new connection. `null`: nothing new. */
    protected abstract fun ask(line: DownloadsLine, seen: Long): Answer<Heard<T>?>

    protected class Heard<T>(
        val rev: Long,
        /** The rest is waiting: asked for at once. */
        val more: Boolean,
        /** There was something in it, and not only that the PC has no list. */
        val news: Boolean,
        val with: (T?) -> T,
    )

    @Synchronized
    fun start() {
        if (started || stopped) return
        started = true
        thread(name = "tether-downloads", isDaemon = true) { work() }
    }

    /** For good: the next look makes a new one. */
    fun stop() {
        stopped = true
        wake.release()
        held?.let { runCatching { it.cut() } }
    }

    /** What an action has changed is shown before the PC tells of it here. */
    protected fun change(with: (T) -> T) {
        do {
            val old = _ui.value ?: return
        } while (!_ui.compareAndSet(old, with(old)))
    }

    private fun hear(heard: Heard<T>) {
        do {
            val old = _ui.value
        } while (!_ui.compareAndSet(old, heard.with(old)))
    }

    private fun work() {
        var seen = 0L
        var failures = 0

        fun drop() {
            held?.let { runCatching { it.cut() } }
            held = null
        }

        fun failed() {
            drop()
            // One lost connection is not worth a blink.
            if (failures > 0) _ui.value = null
            wake.tryAcquire(pauses[failures.coerceAtMost(pauses.lastIndex)], TimeUnit.MILLISECONDS)
            failures++
        }

        while (!stopped) {
            try {
                val on = held ?: when (val opened = port.open()) {
                    is Answer.Ok -> opened.value.also {
                        // Before the next look at `stopped`, so that [stop] either cuts this or is seen.
                        held = it
                        seen = 0
                    }
                    is Answer.Error -> {
                        failed()
                        continue
                    }
                }
                if (stopped) break
                val asked = System.nanoTime()
                when (val answer = ask(on, seen)) {
                    is Answer.Ok -> {
                        failures = 0
                        val heard = answer.value
                        val news = heard != null && heard.news && heard.rev != seen
                        if (heard != null) {
                            seen = heard.rev
                            hear(heard)
                        }
                        val gap = when {
                            !news -> (soonMs - (System.nanoTime() - asked) / 1_000_000).coerceAtLeast(gapMs)
                            heard.more -> 0
                            else -> gapMs
                        }
                        if (gap > 0) wake.tryAcquire(gap, TimeUnit.MILLISECONDS)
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
        _ui.value = null
    }

    protected companion object {
        const val WAIT_SECONDS = 30
        val PAUSES get() = longArrayOf(1_000, 2_000, 5_000)
        const val GAP_MS = 100L
        const val SOON_MS = 1_000L
    }
}

/** The whole list, while the page Downloads is on the screen. */
class DownloadsFeed(port: DownloadsPort, pauses: LongArray = PAUSES, gapMs: Long = GAP_MS, soonMs: Long = SOON_MS) :
    DownloadsWatch<DownloadsList>(port, pauses, gapMs, soonMs) {

    override fun ask(line: DownloadsLine, seen: Long): Answer<Heard<DownloadsList>?> =
        when (val answer = line.wait(WAIT_SECONDS, seen)) {
            is Answer.Ok -> Answer.Ok(
                answer.value?.let { now ->
                    Heard(now.rev, now.more, now.are == DownloadsAre.Listed) { (it ?: DownloadsList.NOTHING).with(now) }
                },
            )
            is Answer.Error -> answer
        }

    fun show(row: Download) = change { it.with(row) }
    fun drop(id: String) = change { it.without(id) }
    fun after(after: After) = change { it.copy(after = after) }
}

/** The downloads in short, while Home is on the screen. */
class DownloadsCardFeed(port: DownloadsPort, pauses: LongArray = PAUSES, gapMs: Long = GAP_MS, soonMs: Long = SOON_MS) :
    DownloadsWatch<DownloadsCard>(port, pauses, gapMs, soonMs) {

    override fun ask(line: DownloadsLine, seen: Long): Answer<Heard<DownloadsCard>?> =
        when (val answer = line.card(WAIT_SECONDS, seen)) {
            is Answer.Ok -> Answer.Ok(
                answer.value?.let { card -> Heard(card.rev, more = false, news = card.are == DownloadsAre.Listed) { card } },
            )
            is Answer.Error -> answer
        }
}
