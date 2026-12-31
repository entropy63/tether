package app.tether.phone.link

import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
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
    fun list(files: Int): List<Int>? = if (all && other.isEmpty()) null else (0 until files).filter { it in this }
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
class DownloadLook(private val port: DownloadsPort, private val minuteMs: Long = 60_000) {
    private val _ui = MutableStateFlow(LookUi())
    val ui: StateFlow<LookUi> = _ui.asStateFlow()

    private sealed interface Do {
        class Look(val begin: (DownloadsLine) -> Answer<DownloadAnswer>) : Do
        data object More : Do
        data object Add : Do
        data object Stop : Do
    }

    private val todo = LinkedBlockingQueue<Do>()
    @Volatile private var stopped = false
    @Volatile private var line: DownloadsLine? = null
    private var started = false

    /** The app is in front: only then the PC is reminded that somebody still looks at what it found. */
    @Volatile var seen = true

    // Only the working thread uses it.
    private var look: String? = null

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
        line?.let { runCatching { it.cut() } }
    }

    private fun drop() {
        line?.let { runCatching { it.cut() } }
        line = null
        look = null
    }

    private fun back(why: String) {
        look = null
        _ui.value = LookUi(why = why)
    }

    private fun work() {
        while (!stopped) {
            try {
                when (val next = todo.poll(minuteMs, TimeUnit.MILLISECONDS)) {
                    is Do.Look -> look(next.begin)
                    Do.More -> page((_ui.value.found?.page ?: continue) + 1)
                    Do.Add -> add()
                    Do.Stop -> break
                    // The PC forgets it after two.
                    null -> if (seen && look != null) page(1)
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
                said = on.ask(DownloadAsk.lookResult(begun.look, 1, WAIT_SECONDS))
            } while (!stopped && (said as? Answer.Ok)?.value == DownloadAnswer.Looking)
        }
        if (!stopped) show(said, more = false)
    }

    /** Page 1 again is only to say that somebody still looks. */
    private fun page(page: Int) {
        val on = line ?: return
        val said = on.ask(DownloadAsk.lookResult(look ?: return, page, 0))
        if (stopped || page == 1 && (said as? Answer.Ok)?.value is DownloadAnswer.Ready) return
        show(said, more = true)
    }

    private fun show(said: Answer<DownloadAnswer>, more: Boolean) {
        when (val answer = (said as? Answer.Ok)?.value) {
            is DownloadAnswer.Ready -> _ui.update {
                val before = it.found?.files.orEmpty().takeIf { more }.orEmpty()
                it.copy(
                    step = LookStep.Ready,
                    found = answer.copy(files = (before + answer.files).distinctBy { file -> file.n }),
                    folder = it.folder ?: answer.folders.firstOrNull()?.n,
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
            is DownloadAnswer.Added -> {
                look = null
                _ui.update { it.copy(step = LookStep.Added, adding = false) }
            }
            // The look stays, except when it is the look that is gone.
            is DownloadAnswer.No ->
                if (answer.why == "no_such_look") back(answer.why) else _ui.update { it.copy(adding = false, why = answer.why) }
            null -> {
                drop()
                back(NO_ANSWER)
            }
            else -> _ui.update { it.copy(adding = false, why = "unknown") }
        }
    }

    companion object {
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
