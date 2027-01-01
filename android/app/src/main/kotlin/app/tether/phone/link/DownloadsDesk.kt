package app.tether.phone.link

import java.util.concurrent.Executors
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

data class AskedPassword(
    val id: String,
    /** The archive goes once it is unpacked. */
    val delete: Boolean,
    /** The last one was wrong. */
    val wrong: Boolean,
)

/** Why an action did not work: a code of the PC's, and the download it was for. */
data class Refused(val why: String, val id: String? = null)

/** So many files are still on the PC's disk; [why] is a code. */
data class Stayed(val files: Int, val why: String?)

/** What the page Downloads knows besides the list itself. */
data class DeskUi(
    /** The finished ones of the pages loaded so far, the newest first. */
    val finished: List<Download> = emptyList(),
    /** There are more of them on the PC. */
    val more: Boolean = false,
    /** At least the first page is there. */
    val loaded: Boolean = false,
    /** The rows an action is on its way for, by id. */
    val busy: Set<String> = emptySet(),
    /** "Start it" was pressed and not answered yet. */
    val starting: Boolean = false,
    /** The last action did not work. */
    val refused: Refused? = null,
    /** An archive waits for its password. */
    val asked: AskedPassword? = null,
    /** What was taken off the list and could not be moved to the Recycle Bin. */
    val stayed: Stayed? = null,
    /** What happens when all have finished is being changed. */
    val choosing: Boolean = false,
) {
    override fun toString() = "DeskUi"
}

/**
 * The page Downloads: the [feed] with what changes by itself, and a second connection for what the person does,
 * which can take a minute. That one is opened with the first action. From [start] to [stop], then over for good.
 */
class DownloadsDesk(
    private val port: DownloadsPort,
    private val feed: DownloadsFeed = DownloadsFeed(port),
    private val clock: () -> Long = { System.nanoTime() / 1_000_000 },
    private val retryMs: Long = 5_000,
) {
    val list: StateFlow<DownloadsList?> get() = feed.ui
    private val _ui = MutableStateFlow(DeskUi())
    val ui: StateFlow<DeskUi> = _ui.asStateFlow()

    private val hands: ScheduledExecutorService = Executors.newSingleThreadScheduledExecutor { work ->
        Thread(work, "tether-downloads-do").apply { isDaemon = true }
    }
    @Volatile private var stopped = false
    @Volatile private var line: DownloadsLine? = null
    /** For [after] alone: a countdown does not wait until a big file is deleted. */
    @Volatile private var quick: DownloadsLine? = null

    // Only the thread of [hands] uses these.
    private var usedAt = 0L
    private var pages = 0
    /** What the loaded pages belong to: how many finished ones there are, and which telling of the list it was. */
    private var loadedFor: Pair<Int, Int>? = null
    private var again: ScheduledFuture<*>? = null

    fun start() = feed.start()

    fun stop() {
        stopped = true
        feed.stop()
        hands.shutdownNow()
        line?.let { runCatching { it.cut() } }
        quick?.let { runCatching { it.cut() } }
    }

    private fun work(work: () -> Unit) {
        if (stopped) return
        // Stopped in between: then nobody waits for it.
        runCatching { hands.execute { if (!stopped) runCatching(work) } }
    }

    private fun drop() {
        line?.let { runCatching { it.cut() } }
        line = null
    }

    private fun ask(ask: DownloadAsk): Answer<DownloadAnswer> {
        // One that has been quiet for long may be dead without anybody knowing.
        if (line != null && clock() - usedAt > QUIET_MS) drop()
        val on = line ?: when (val opened = port.open()) {
            is Answer.Ok -> opened.value.also { line = it }
            is Answer.Error -> return opened
        }
        // As in [stop], which either sees the line or is seen here.
        if (stopped) {
            drop()
            return Answer.Error(LinkCode.Unreachable)
        }
        val answer = if (ask.keeps) keep(on, ask) else on.ask(ask)
        usedAt = clock()
        if (answer is Answer.Error) drop()
        return answer
    }

    /**
     * A PC from before `keep` would delete the file, and the list on the screen can be from before a lost connection:
     * the PC at the end of this very line has to say that it can.
     */
    private fun keep(on: DownloadsLine, ask: DownloadAsk): Answer<DownloadAnswer> = when (val now = on.wait(WAIT_SECONDS, 0)) {
        is Answer.Error -> now
        is Answer.Ok -> if (now.value?.canKeep == true) on.ask(ask) else Answer.Ok(DownloadAnswer.No(CANNOT_KEEP))
    }

    fun startGopeed() {
        if (_ui.value.starting) return
        _ui.update { it.copy(starting = true, refused = null) }
        work {
            val answer = ask(DownloadAsk.Start)
            _ui.update { it.copy(starting = false, refused = whyNot(answer)?.let(::Refused)) }
        }
    }

    /** Anything with one download: it is shown as the PC says it is afterwards. */
    fun act(id: String, ask: DownloadAsk) {
        if (id in _ui.value.busy) return
        _ui.update { it.copy(busy = it.busy + id, refused = null, stayed = null) }
        work {
            val answer = ask(ask)
            val said = (answer as? Answer.Ok)?.value
            if (said is DownloadAnswer.Row) feed.show(said.row)
            if (said is DownloadAnswer.Removed) feed.drop(id)
            // The word is that of a file which cannot be unpacked. Here the download manager cannot do it (any more).
            val why = whyNot(answer).let { if (ask.keeps && it == "unsupported") CANNOT_KEEP else it }
            val password = ask.unpacks != null && (why == "needs_password" || why == "wrong_password")
            _ui.update { ui ->
                ui.copy(
                    busy = ui.busy - id,
                    refused = why?.takeUnless { password }?.let { Refused(it, id) },
                    // Any other end of it: the password was right, or is no longer what is missing.
                    asked = if (password) AskedPassword(id, ask.unpacks == true, why == "wrong_password") else ui.asked?.takeIf { it.id != id },
                    finished = if (said is DownloadAnswer.Removed) ui.finished.filter { it.id != id } else ui.finished,
                    stayed = (said as? DownloadAnswer.Removed)?.takeIf { it.stayed > 0 }?.let { Stayed(it.stayed, it.why) },
                )
            }
        }
    }

    fun after(action: AfterAction) {
        if (stopped || _ui.value.choosing && action != AfterAction.Nothing) return
        _ui.update { it.copy(refused = null, choosing = true) }
        thread(name = "tether-downloads-after", isDaemon = true) {
            val answer = runCatching {
                when (val opened = port.open()) {
                    is Answer.Error -> opened
                    is Answer.Ok -> {
                        quick = opened.value
                        // Also when the page is being left: it was asked for.
                        try {
                            opened.value.ask(DownloadAsk.after(action))
                        } finally {
                            quick = null
                            opened.value.cut()
                        }
                    }
                }
            }.getOrElse { Answer.Error(LinkCode.Unreachable) }
            ((answer as? Answer.Ok)?.value as? DownloadAnswer.AfterIs)?.let { feed.after(it.after) }
            _ui.update { it.copy(refused = whyNot(answer)?.let(::Refused), choosing = false) }
        }
    }

    /** The list has changed. The pages of finished ones are loaded again when they can be other ones now. */
    fun heard(list: DownloadsList) = work {
        val now = list.finished to list.whole
        if (now == loadedFor && _ui.value.finished.none { it.id in list.gone }) return@work
        loadedFor = now
        load(1..pages.coerceAtLeast(1), emptyList())
    }

    fun loadMore() = work {
        when {
            !_ui.value.more -> {}
            // Those that are here could not be loaded anew yet: that is not forgotten over the next page.
            again?.isDone == false -> load(1..pages + 1, emptyList())
            else -> load(pages + 1..pages + 1, _ui.value.finished)
        }
    }

    private fun load(which: IntRange, before: List<Download>) {
        again?.cancel(false)
        var rows = before
        for (page in which) {
            val got = (ask(DownloadAsk.finished(page)) as? Answer.Ok)?.value as? DownloadAnswer.FinishedPage
            if (got == null) {
                // Only while the page is on the screen: [stop] ends this too.
                again = hands.schedule({ if (!stopped) runCatching { load(which, before) } }, retryMs, TimeUnit.MILLISECONDS)
                return
            }
            // Rows move to other pages when something finishes: one that is there twice is dropped.
            rows = (rows + got.rows).distinctBy { it.id }
            pages = page
            _ui.update { it.copy(finished = if (page == which.last || page >= got.pages) rows else it.finished, more = page < got.pages, loaded = true) }
            if (page >= got.pages) return
        }
    }

    /** Another sheet: what was said in the last one is over. */
    fun forget() = _ui.update { it.copy(refused = null, asked = null, stayed = null) }

    /** It has been on the screen for long enough. */
    fun said(refused: Refused) = _ui.update { if (it.refused == refused) it.copy(refused = null) else it }

    /** The password was being asked for when the app was left, for example to copy it. */
    fun goOn(asked: AskedPassword?) = _ui.update { it.copy(asked = asked) }

    companion object {
        /** A word of the phone's own. */
        const val CANNOT_KEEP = "cannot_keep"

        private const val QUIET_MS = 20_000L

        /** The most there is. Who has seen nothing yet is answered at once. */
        private const val WAIT_SECONDS = 30

        /** `still_working` is no failure: the list shows what comes of it. */
        private fun whyNot(answer: Answer<DownloadAnswer>): String? = when (answer) {
            is Answer.Error -> "no_answer"
            is Answer.Ok -> (answer.value as? DownloadAnswer.No)?.why?.takeIf { it != "still_working" }
        }
    }
}

/** The finished ones for the page: those of the [pages], with what the list knows newer of them. */
fun finishedOf(list: DownloadsList, pages: List<Download>): List<Download> {
    val paged = pages.mapTo(mutableSetOf()) { it.id }
    // Not on the pages: it has only just finished, or long ago and its page is not loaded yet.
    val (timed, others) = list.done.filter { it.id !in paged }.partition { it.finished != null }
    val rows = pages.filterNot { it.id in list.gone }.map { list.rows[it.id] ?: it }.filterNot { it.active }.toMutableList()
    for (row in timed.sortedByDescending { it.finished }) {
        // The newest first, as on the pages.
        val at = rows.indexOfFirst { it.finished != null && it.finished < row.finished!! }
        rows.add(if (at < 0) rows.size else at, row)
    }
    return others + rows
}
