package app.tether.phone.link

import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock
import kotlin.concurrent.thread
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

/** Which files are wanted: all but some, or only some. There can be very many, and few are touched. */
data class Ticks(val all: Boolean = true, val other: Set<Int> = emptySet()) {
    operator fun contains(n: Int) = (n in other) != all
    fun turned(n: Int) = copy(other = if (n in other) other - n else other + n)
    fun count(files: Int) = if (all) files - other.size else other.size

    /** The numbers of the ticked ones, which the PC gives from 0 on without gaps; `null`: all of them. */
    fun list(files: Int): List<Int>? = if (count(files) == files) null else (0 until files).filter { it in this }
}

enum class LookStep { Link, Looking, Ready, Added }

/** How adding a download goes. */
data class LookUi(
    val step: LookStep = LookStep.Link,
    /** What the PC found; its files are those of all pages loaded so far. */
    val found: DownloadAnswer.Ready? = null,
    val ticks: Ticks = Ticks(),
    /** The [LookFolder.n] it goes to. */
    val folder: Int? = null,
    /** "Download" was pressed and is not answered yet. */
    val adding: Boolean = false,
    /** Why it did not work: a code. */
    val why: String? = null,
    /** So many of what was wanted could not be added, and so many were. */
    val missing: Int = 0,
    val added: Int = 0,
) {
    /** Bytes of the ticked files; `null` when that is not known. */
    val ticked: Long?
        get() {
            val found = found ?: return null
            val sizes = found.files.associate { it.n to it.size }
            val touched = ticks.other.map { sizes[it] ?: return null }.sum()
            return if (ticks.all) found.size?.let { (it - touched).coerceAtLeast(0) } else touched
        }

    override fun toString() = "LookUi($step)"
}

/**
 * One look at a link or a torrent, on a connection of its own: the look belongs to it, so [stop] ends both.
 * The link itself is not kept here.
 */
class DownloadLook(
    private val port: DownloadsPort,
    private val minuteMs: Long = 60_000,
    /** A PC that says at once that it knows nothing new is asked no more often. */
    private val soonMs: Long = 1_000,
) {
    private val _ui = MutableStateFlow(LookUi())
    val ui: StateFlow<LookUi> = _ui.asStateFlow()

    private sealed interface Do {
        class Look(val begin: (DownloadsLine) -> Answer<DownloadAnswer>) : Do
        data object More : Do
        data object Back : Do
        data object Add : Do
        data object Stop : Do
    }

    private val todo = LinkedBlockingQueue<Do>()
    @Volatile private var stopped = false
    @Volatile private var line: DownloadsLine? = null
    private var started = false

    /**
     * The app is in front. Otherwise the PC is asked nothing more, and after two minutes it has forgotten the
     * look: then it is over here too, and its connection is closed.
     */
    @Volatile var seen = true
        set(value) {
            // Back again: the PC is told at once, or its two minutes could run out before the next reminder.
            if (value && !field) todo += Do.Back
            field = value
            wake()
        }

    private val lock = ReentrantLock()
    private val changed = lock.newCondition()

    // Only the working thread uses these.
    private var look: String? = null
    /** A page of files the PC had no time for. */
    private var again: Int? = null

    fun link(link: String) = begin { it.ask(DownloadAsk.look(link)) }

    fun torrent(content: ByteArray) = torrent { content }

    /** [read] gives the content of the file, or `null`; it may take its time. */
    fun torrent(read: () -> ByteArray?) = begin { line ->
        val content = read()
        when {
            content == null || content.isEmpty() -> Answer.Ok(DownloadAnswer.No("bad_torrent"))
            content.size > TORRENT_BYTES -> Answer.Ok(DownloadAnswer.No("too_large"))
            else -> line.torrent(content)
        }
    }

    @Synchronized
    private fun begin(how: (DownloadsLine) -> Answer<DownloadAnswer>) {
        if (stopped || _ui.value.step == LookStep.Looking) return
        _ui.value = LookUi(LookStep.Looking)
        todo += Do.Look(how)
        if (started) return
        started = true
        thread(name = "tether-download-look", isDaemon = true) { work() }
    }

    /** The next page of files. */
    fun more() {
        val found = _ui.value.found ?: return
        if (found.page < found.pages && Do.More !in todo) todo += Do.More
    }

    fun turn(n: Int) = _ui.update { it.copy(ticks = it.ticks.turned(n)) }

    fun turnAll(on: Boolean) = _ui.update { it.copy(ticks = Ticks(on)) }

    fun folder(n: Int) = _ui.update { it.copy(folder = n) }

    fun download() {
        val now = _ui.value
        val found = now.found ?: return
        if (now.adding || now.folder == null || found.webPage || now.ticks.count(found.count) == 0 && found.count > 0) return
        _ui.update { it.copy(adding = true, why = null) }
        todo += Do.Add
    }

    /** For good. What was found is given up, and nothing is downloaded. */
    fun stop() {
        stopped = true
        todo += Do.Stop
        wake()
        line?.let { runCatching { it.cut() } }
    }

    private fun wake() = lock.withLock { changed.signalAll() }

    /** Waits for [ms] at most; `true` as soon as [met]. */
    private fun until(ms: Long, met: () -> Boolean): Boolean = lock.withLock {
        var left = TimeUnit.MILLISECONDS.toNanos(ms)
        while (!met()) {
            if (left <= 0) return false
            left = changed.awaitNanos(left)
        }
        true
    }

    private fun drop() {
        line?.let { runCatching { it.cut() } }
        line = null
        look = null
        again = null
    }

    private fun back(why: String) {
        look = null
        again = null
        _ui.value = LookUi(why = why)
    }

    /** Nobody has looked for so long that the PC has forgotten it. */
    private fun forgotten() {
        drop()
        back("no_such_look")
    }

    private fun work() {
        var unseen = 0
        while (!stopped) {
            try {
                val page = again
                val next = todo.poll(if (page != null && seen) soonMs else minuteMs, TimeUnit.MILLISECONDS)
                if (next != null || seen) unseen = 0
                when (next) {
                    is Do.Look -> look(next.begin)
                    Do.More -> page((_ui.value.found?.page ?: continue) + 1)
                    Do.Back -> if (look != null) page(again ?: 1)
                    Do.Add -> add()
                    Do.Stop -> break
                    null -> when {
                        look == null -> {}
                        seen -> page(page ?: 1)
                        // The PC forgets it after two.
                        ++unseen >= 2 -> forgotten()
                    }
                }
            } catch (e: InterruptedException) {
                break
            } catch (e: Exception) {
                // Never crash the app over one round.
                drop()
                back(NO_ANSWER)
            }
        }
        drop()
    }

    private fun look(begin: (DownloadsLine) -> Answer<DownloadAnswer>) {
        // What was looked at before goes with its connection.
        drop()
        val on = when (val opened = port.open()) {
            is Answer.Ok -> opened.value.also { line = it }
            is Answer.Error -> return back(NO_ANSWER)
        }
        // As with [stop], which either sees the line or is seen here.
        if (stopped) return
        var said = begin(on)
        ((said as? Answer.Ok)?.value as? DownloadAnswer.Look)?.let { begun ->
            look = begun.look
            do {
                if (!until(minuteMs * 2) { seen || stopped }) return forgotten()
                if (stopped) return
                val asked = System.nanoTime()
                said = on.ask(DownloadAsk.lookResult(begun.look, 1, WAIT_SECONDS))
                val looking = (said as? Answer.Ok)?.value == DownloadAnswer.Looking
                if (looking) until(soonMs - (System.nanoTime() - asked) / 1_000_000) { stopped }
            } while (looking && !stopped)
        }
        if (!stopped) show(said, more = false)
    }

    /** Page 1 again is only to say that somebody still looks. */
    private fun page(page: Int) {
        val on = line ?: return
        val said = on.ask(DownloadAsk.lookResult(look ?: return, page, 0))
        if (stopped) return
        val answer = (said as? Answer.Ok)?.value
        // Refused for now: what was found and ticked stays, and the page is asked for again.
        if (answer is DownloadAnswer.No && answer.why != "no_such_look") {
            if (page > 1) {
                again = page
                _ui.update { it.copy(why = answer.why) }
            }
            return
        }
        if (page == 1 && answer is DownloadAnswer.Ready) return
        if (again != null) {
            again = null
            _ui.update { it.copy(why = null) }
        }
        show(said, more = true)
    }

    private fun show(said: Answer<DownloadAnswer>, more: Boolean) {
        when (val answer = (said as? Answer.Ok)?.value) {
            is DownloadAnswer.Ready -> _ui.update {
                val before = it.found?.files.orEmpty().takeIf { more }.orEmpty()
                it.copy(
                    step = LookStep.Ready,
                    found = answer.copy(files = (before + answer.files).distinctBy { file -> file.n }),
                    // One chosen that is no longer offered is not swapped for another one unasked.
                    folder = (if (more) it.folder else answer.folders.firstOrNull()?.n)?.takeIf { n -> answer.folders.any { f -> f.n == n } },
                )
            }
            is DownloadAnswer.LookFailed -> back(answer.why)
            is DownloadAnswer.No -> back(answer.why)
            null -> {
                drop()
                back(NO_ANSWER)
            }
            else -> back("unknown")
        }
    }

    private fun add() {
        val now = _ui.value
        val found = now.found ?: return
        val on = line ?: return back(NO_ANSWER)
        // One file alone is not asked about, and all of them are not counted up.
        val said = on.ask(DownloadAsk.download(look ?: return, now.folder ?: return, now.ticks.list(found.count)))
        when (val answer = (said as? Answer.Ok)?.value) {
            is DownloadAnswer.Added -> added(answer)
            // The look stays, except when it is the look that is gone.
            is DownloadAnswer.No -> when (answer.why) {
                "no_such_look" -> back(answer.why)
                // No error: the PC goes on with it, and the list shows what comes of it.
                "still_working" -> added(DownloadAnswer.Added(emptyList(), 0))
                else -> _ui.update { it.copy(adding = false, why = answer.why) }
            }
            null -> {
                drop()
                // It may have been added all the same: a second try without a look at the list could add it twice.
                back(MAYBE_ADDED)
            }
            else -> _ui.update { it.copy(adding = false, why = "unknown") }
        }
    }

    private fun added(answer: DownloadAnswer.Added) {
        look = null
        again = null
        _ui.update { it.copy(step = LookStep.Added, adding = false, why = null, missing = answer.missing, added = answer.ids.size) }
    }

    companion object {
        /** Not a code of the PC's: it did not say what became of "Download". */
        const val MAYBE_ADDED = "maybe_added"

        private const val WAIT_SECONDS = 20
        private const val NO_ANSWER = "no_answer"
        private const val LINK_BYTES = 8 * 1024
        private const val TORRENT_BYTES = 4 * 1024 * 1024

        /** One link the PC takes: http, https or a magnet, and nothing beside it. `null`: it is none. */
        fun linkIn(text: String): String? = text.trim().takeIf { link ->
            link.length <= LINK_BYTES && link.none { it.isWhitespace() || it.isISOControl() } &&
                link.encodeToByteArray().size <= LINK_BYTES &&
                (WEB.matches(link) || link.startsWith("magnet:?", ignoreCase = true))
        }

        private val WEB = Regex("https?://[^/?#]+.*", RegexOption.IGNORE_CASE)
    }
}
