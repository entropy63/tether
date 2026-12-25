package app.tether.phone.clip

import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/**
 * The one long-running `logcat` that shows when Android kept a clipboard change from
 * the app. Each line is handed on to be matched and is never stored or printed.
 */
class LogWatcher(
    private val onLine: (String) -> Unit,
    /** It ended without being stopped. */
    private val onEnd: () -> Unit = {},
    private val spawn: () -> Process = {
        // Uid 1000 is Android itself: another app cannot make up the line.
        ProcessBuilder("logcat", "-T", "1", "--uid=1000", "ClipboardService:E", "*:S").start()
    },
) {
    private var process: Process? = null

    val running: Boolean
        @Synchronized get() = process != null

    /** Does nothing when one is running already: there is never more than one. */
    @Synchronized
    fun start() {
        if (process != null) return
        val started = runCatching(spawn).getOrNull() ?: return
        process = started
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
            started.destroy()
            if (died) onEnd()
        }
    }

    @Synchronized
    fun stop() {
        process?.destroy()
        process = null
    }

    companion object {
        /**
         * Whether other processes' log lines reach the app, which is so only after the
         * person allowed it. Blocks while Android asks: not for the main thread.
         */
        fun logsReachUs(ownUid: Int): Boolean = runCatching {
            val dump = ProcessBuilder("logcat", "-d", "-t", "200", "--uid=1000", "-v", "threadtime", "-v", "uid")
                .redirectErrorStream(true)
                .start()
            // Android gives up on an unanswered question after a minute or so.
            val giveUp = thread(isDaemon = true) {
                runCatching { if (!dump.waitFor(90, TimeUnit.SECONDS)) dump.destroy() }
            }
            try {
                dump.inputStream.bufferedReader().useLines { hasForeignLogLines(it, ownUid) }
            } finally {
                dump.destroy()
                giveUp.interrupt()
            }
        }.getOrDefault(false)
    }
}
