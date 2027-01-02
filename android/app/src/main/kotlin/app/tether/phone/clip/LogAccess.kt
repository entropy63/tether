package app.tether.phone.clip

import app.tether.phone.ui.ThisDevice
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/*
 * The log is read for one thing: the line Android writes when it keeps a new copy from
 * an app that is not in front. Lines are matched and dropped. None is stored, shown or
 * sent, and what Tether remembers about them is the time of day.
 */

/**
 * The ways of starting the reader, in the order they are tried. Android decides about
 * log access before logcat looks at any of these options, so they should all fare
 * alike; the others are there to show on a real phone that they do.
 */
enum class LogCommand(val label: String, private val options: List<String>, val namesSender: Boolean) {
    /** The command of the test app that worked, plus the sender's id in the output. */
    Probe("the usual way", listOf("-v", "uid"), true),
    /** Exactly the test app's command. */
    Bare("the test app's exact way", emptyList(), false),
    /** What 0.3.1 ran: only Android's own lines are printed. */
    Old("the way 0.3.1 did", listOf("-v", "uid", "--uid=1000"), true);

    val args: List<String> get() = listOf("logcat", "-T", "1") + options + listOf("ClipboardService:E", "*:S")
}

/**
 * A look through the latest lines, to see whether any of them is somebody else's. Only
 * Android's own are printed, so that no other app's line is ever handed to Tether.
 */
private val DUMP = listOf("logcat", "-d", "-t", "200", "-v", "threadtime", "-v", "uid", "--uid=1000")

private val FROM_SYSTEM = Regex("""^\d\d-\d\d\s+[\d:.]+\s+(?:1000|system):?\s+\d+\s+\d+\s+E\s+ClipboardService\s*:""")
private val ANY_SENDER = Regex("""^\d\d-\d\d\s+[\d:.]+\s+\d+\s+\d+\s+E\s+ClipboardService\s*:""")

/**
 * Whether a line of the reader is one to look at: an error of Android's clipboard
 * service. Where the output names the sender it must be Android itself, so that another
 * app cannot make the line up.
 */
fun isSystemClipboardLine(line: String, command: LogCommand): Boolean =
    (if (command.namesSender) FROM_SYSTEM else ANY_SENDER).containsMatchIn(line)

/** Ends a logcat and waits until it is gone, so that two never run side by side. */
private fun end(process: Process) {
    runCatching {
        process.destroy()
        if (!process.waitFor(END_MS, TimeUnit.MILLISECONDS)) {
            process.destroyForcibly()
            process.waitFor(END_MS, TimeUnit.MILLISECONDS)
        }
    }
}

private const val END_MS = 500L
private const val ERROR_CHARS = 160

/** The one long-running `logcat`. */
class LogWatcher(
    private val onLine: (String) -> Unit,
    /** It ended without being stopped: its exit code and the last thing it complained of. */
    private val onEnd: (code: Int?, error: String?) -> Unit = { _, _ -> },
    private val spawn: (List<String>) -> Process = { ProcessBuilder(it).start() },
) {
    private var process: Process? = null

    val running: Boolean
        @Synchronized get() = process != null

    /** Ends the one that runs, if any, before the new one starts. `false` if it could not. */
    @Synchronized
    fun start(command: List<String>): Boolean {
        stop()
        val started = runCatching { spawn(command) }.getOrNull() ?: return false
        process = started
        var complaint: String? = null
        // logcat's own complaints, not log lines. Read, or a full pipe would stop it.
        val errors = thread(name = "tether-clip-log-err", isDaemon = true) {
            runCatching {
                started.errorStream.bufferedReader().forEachLine {
                    if (it.isNotBlank()) complaint = it.trim().take(ERROR_CHARS)
                }
            }
        }
        thread(name = "tether-clip-log", isDaemon = true) {
            runCatching {
                started.inputStream.bufferedReader().use { reader ->
                    while (true) {
                        val line = reader.readLine() ?: break
                        synchronized(this) { process === started } || break
                        onLine(line)
                    }
                }
            }
            val died = synchronized(this) {
                (process === started).also { if (it) process = null }
            }
            if (died) {
                val code = runCatching {
                    errors.join(END_MS)
                    if (started.waitFor(END_MS, TimeUnit.MILLISECONDS)) started.exitValue() else null
                }.getOrNull()
                started.destroy()
                onEnd(code, complaint)
            }
        }
        return true
    }

    @Synchronized
    fun stop() {
        val old = process ?: return
        process = null
        end(old)
    }
}

/** What "Try other ways" is at. */
data class Trial(val command: LogCommand, val waitSeconds: Int)

/**
 * How an ask ended and how long it took. A no within a second or so is one Android gave
 * by itself; after [NONE] it has neither shown its question nor said no.
 */
data class LogAnswer(val kind: Kind, val seconds: Int) {
    enum class Kind { YES, NO, NONE }
}

/** Where the reading of the log stands. Times are wall clock. */
data class LogState(
    val command: LogCommand = LogCommand.Probe,
    val readerRunning: Boolean = false,
    /** Why the reader is gone, when it was not Tether that ended it. */
    val readerError: String? = null,
    /** Android was asked and has not answered yet. */
    val checking: Boolean = false,
    /** A line that is not Tether's own has reached it since this reader began. */
    val flowing: Boolean = false,
    /** The last ask brought nothing. */
    val refused: Boolean = false,
    /** It came within a minute of a refusal, when Android repeats its answer unasked. */
    val tooSoon: Boolean = false,
    /** Whether Tether was in front at the last ask; `null` before the first. */
    val askedInFront: Boolean? = null,
    /** A window of the system, such as Android's question, came over Tether after asking. */
    val windowSeen: Boolean? = null,
    /** Still waiting after a while, and no window has come up. */
    val quiet: Boolean = false,
    /** How the last ask ended; `null` while it is open and before the first. */
    val answer: LogAnswer? = null,
    val lastLine: Long? = null,
    val trial: Trial? = null,
    val trialResult: String? = null,
)

/** What is kept from one run to the next. */
interface LogMemory {
    /** Log access has worked on this phone before: then Tether may ask on opening. */
    var worked: Boolean
    var command: LogCommand
}

/**
 * Asks Android for the log and keeps the reader. Every function is for the main thread.
 *
 * Android asks the person only when the app is in front at the moment logcat connects.
 * Asked at any other time it says no without a word, and repeats that for a minute. So
 * nothing here asks from the background.
 */
class LogAccess(
    /** Runs on the main thread. */
    private val scope: CoroutineScope,
    private val granted: () -> Boolean,
    private val inFront: () -> Boolean,
    private val memory: LogMemory,
    private val ownUid: Int,
    /** A line of Android's clipboard service. */
    private val onLine: (String) -> Unit,
    private val changed: () -> Unit,
    private val clock: () -> Long,
    private val time: () -> Long = System::currentTimeMillis,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    private val spawn: (List<String>) -> Process = { ProcessBuilder(it).start() },
) {
    private val _state = MutableStateFlow(LogState(command = memory.command))
    val state: StateFlow<LogState> = _state.asStateFlow()

    private val watcher = LogWatcher(::line, ::ended, spawn)
    private var check: Job? = null
    private var dump: Process? = null
    private var trying: Job? = null
    private var askedAt: Long? = null
    private var refusedAt: Long? = null
    private var restarts = 0

    private fun update(change: LogState.() -> LogState) {
        _state.value = _state.value.change()
        changed()
    }

    /** The person pressed Allow: a new reader and a new question, at once. */
    fun ask(command: LogCommand = memory.command) {
        stopTrying()
        restarts = 0
        begin(command)
    }

    /** Tether came to the front: ask again, if this has worked before and no longer does. */
    fun auto() {
        restarts = 0
        if (trying?.isActive == true || _state.value.checking || !memory.worked) return
        if (!granted() || !inFront()) return
        if (_state.value.flowing && watcher.running) return
        if (askedAt?.let { clock() - it <= ASK_AGAIN_MS } == true) return
        begin(memory.command)
    }

    private fun begin(command: LogCommand) {
        if (!granted()) return
        val now = clock()
        askedAt = now
        val soon = refusedAt?.let { now - it < MEMORY_MS } == true
        endCheck()
        val front = inFront()
        val started = watcher.start(command.args)
        update {
            copy(
                command = command,
                readerRunning = started,
                readerError = if (started) null else "logcat could not be started",
                checking = true, flowing = false, refused = false, tooSoon = false,
                askedInFront = front, windowSeen = false, answer = null, quiet = false,
            )
        }
        check = scope.launch {
            // No window by now means the box is probably not coming.
            val quiet = launch {
                delay(QUIET_MS)
                if (_state.value.windowSeen != true) update { copy(quiet = true) }
            }
            delay(CHECK_AFTER_MS)
            val kind = answer(now)
            quiet.cancel()
            finish(command, soon, LogAnswer(kind, ((clock() - now) / 1000).toInt()))
        }
    }

    /**
     * Ask until Android has answered. A look through the log that is being held up ends
     * by itself after five seconds (liblog's limit for `-d`) with nothing, while one that
     * was turned away is over at once: so a slow empty one means the question is open.
     */
    private suspend fun answer(asked: Long): LogAnswer.Kind {
        while (true) {
            val began = clock()
            if (othersSeen() ?: return LogAnswer.Kind.NO) return LogAnswer.Kind.YES
            if (clock() - began < HELD_MS) return LogAnswer.Kind.NO
            if (clock() - asked >= GIVE_UP_MS) return LogAnswer.Kind.NONE
        }
    }

    /** One look through the log: whether it held others' lines; `null` if logcat would not start. */
    private suspend fun othersSeen(): Boolean? = coroutineScope {
        val process = runCatching { spawn(DUMP) }.getOrNull() ?: return@coroutineScope null
        dump = process
        // logcat ends by itself; this is only in case one does not.
        val limit = launch {
            delay(DUMP_LIMIT_MS)
            process.destroy()
        }
        try {
            withContext(io) {
                runCatching {
                    process.inputStream.bufferedReader().useLines { hasForeignLogLines(it, ownUid) }
                }.getOrDefault(false)
            }
        } finally {
            limit.cancel()
            process.destroy()
        }
    }

    private fun finish(command: LogCommand, soon: Boolean, ended: LogAnswer) {
        dump = null
        val flowing = _state.value.flowing
        when {
            ended.kind == LogAnswer.Kind.YES -> {
                // Android has just said yes, so a reader started now is sure to get the
                // lines; the first may have been turned away a moment before.
                if (!flowing) watcher.start(command.args)
                worked(command)
                update {
                    copy(
                        checking = false, flowing = true, refused = false, tooSoon = false,
                        readerRunning = watcher.running, readerError = null, answer = ended,
                    )
                }
            }
            flowing -> update { copy(checking = false, answer = ended) }
            else -> {
                // A reader that was turned away never gets the lines, so it goes. One whose
                // question is still open may yet be let in.
                if (ended.kind == LogAnswer.Kind.NO) {
                    refusedAt = clock()
                    watcher.stop()
                }
                update {
                    copy(
                        checking = false, refused = true, tooSoon = soon,
                        readerRunning = watcher.running, answer = ended,
                    )
                }
            }
        }
    }

    private fun worked(command: LogCommand) {
        refusedAt = null
        memory.worked = true
        memory.command = command
    }

    /** On the reader's thread. */
    private fun line(line: String) {
        val command = _state.value.command
        if (!isSystemClipboardLine(line, command)) return
        scope.launch {
            if (!watcher.running) return@launch
            worked(command)
            update { copy(flowing = true, refused = false, tooSoon = false, lastLine = time()) }
            onLine(line)
        }
    }

    /** On the reader's thread: the reader died. */
    private fun ended(code: Int?, error: String?) {
        scope.launch {
            if (watcher.running) return@launch
            val why = listOfNotNull(code?.let { "code $it" }, error).joinToString(": ").ifEmpty { "it ended" }
            update { copy(readerRunning = false, readerError = why, flowing = false) }
            if (_state.value.checking || restarts >= MOST_RESTARTS) return@launch
            restarts++
            delay(RESTART_AFTER_MS)
            if (!watcher.running && !_state.value.checking && inFront()) begin(_state.value.command)
        }
    }

    /** A window came over Tether. */
    fun windowLost() {
        if (_state.value.checking) update { copy(windowSeen = true) }
    }

    /** How long until Android asks the person again, after a no. */
    private fun waitLeft() = refusedAt?.let { it + MEMORY_MS - clock() } ?: 0

    /** Try each other way, a minute apart, and say which one worked. */
    fun tryOthers() {
        if (trying?.isActive == true || !granted() || _state.value.flowing) return
        val last = _state.value.command
        val order = if (_state.value.askedInFront == null) LogCommand.entries
        else LogCommand.entries.filter { it != last }
        restarts = 0
        update { copy(trialResult = null) }
        trying = scope.launch {
            for (command in order) {
                var wait = waitLeft()
                while (wait > 0) {
                    update { copy(trial = Trial(command, ((wait + 999) / 1000).toInt())) }
                    delay(minOf(wait, 1000))
                    wait = waitLeft()
                }
                if (!inFront()) {
                    update { copy(trial = null, trialResult = "Stopped, because Tether left the screen.") }
                    return@launch
                }
                update { copy(trial = Trial(command, 0)) }
                begin(command)
                check?.join()
                if (_state.value.answer?.kind == LogAnswer.Kind.NONE) {
                    // Whatever is asked now only queues behind the question Android holds.
                    update { copy(trial = null, trialResult = "Stopped: Android has not answered. Restart the ${ThisDevice.word}.") }
                    return@launch
                }
                if (_state.value.flowing) {
                    update { copy(trial = null, trialResult = "It worked ${command.label}.") }
                    return@launch
                }
            }
            update { copy(trial = null, trialResult = "No way of asking worked.") }
        }
    }

    private fun stopTrying() {
        trying?.cancel()
        trying = null
        if (_state.value.trial != null) update { copy(trial = null) }
    }

    private fun endCheck() {
        check?.cancel()
        check = null
        dump?.destroy()
        dump = null
    }

    fun stop() {
        stopTrying()
        endCheck()
        watcher.stop()
        update { copy(readerRunning = false, checking = false, flowing = false) }
    }

    private companion object {
        /** Time for the box to come up before the second question joins it. */
        const val CHECK_AFTER_MS = 800L
        /** How long Tether waits; Android itself holds a question for several minutes. */
        const val GIVE_UP_MS = 90_000L
        /** A look through the log that took this long was held up, not turned away. */
        const val HELD_MS = 3_000L
        const val DUMP_LIMIT_MS = 15_000L
        const val QUIET_MS = 10_000L
        /** How long Android repeats an answer without asking. */
        const val MEMORY_MS = 61_000L
        const val ASK_AGAIN_MS = 65_000L
        const val RESTART_AFTER_MS = 10_000L
        const val MOST_RESTARTS = 3
    }
}

/** Whether the process may read the log at all: group `log`, from `/proc/self/status`. */
fun hasLogGroup(status: String): Boolean =
    status.lineSequence().firstOrNull { it.startsWith("Groups:") }
        ?.removePrefix("Groups:")?.split(' ', '\t')?.contains("1007") == true
