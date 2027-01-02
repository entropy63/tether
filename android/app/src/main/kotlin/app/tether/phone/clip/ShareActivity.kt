package app.tether.phone.clip

import android.content.Intent
import android.os.Bundle
import android.os.PowerManager
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import app.tether.phone.Pc
import app.tether.phone.R
import app.tether.phone.TetherApp
import app.tether.phone.link.DownloadLook
import app.tether.phone.ui.LocalSheetGuarded
import app.tether.phone.ui.StopWords
import app.tether.phone.ui.downloads.AddDownloadSheet
import app.tether.phone.ui.downloads.ShareSheet
import app.tether.phone.ui.downloads.whyText
import app.tether.phone.ui.theme.TetherTheme
import app.tether.phone.ui.theme.colors
import kotlin.concurrent.thread

/**
 * "Share" to Tether. It shows nothing but a short message, and stays just long enough
 * to open what was shared: the permission to read it ends with this window. Only a link or a torrent
 * that the PC could download brings up a question first, and so does every link or torrent that is opened
 * with Tether: a web page can do that, and nothing goes to the clipboard without the person.
 */
class ShareActivity : ComponentActivity() {
    /** The question or what comes after it is on the screen, and nothing is being read for the clipboard. */
    private var asks = false
    /** The person has gone elsewhere. */
    private var left = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val app = application as TetherApp
        val engine = app.clipboard as? ClipboardEngine
        // Recreated or without anything to keep: nothing to do a second time.
        if (engine == null || savedInstanceState != null) return finish()
        engine.ensureService()
        // The PC in use now. What is asked in this window goes to it, also if that changes meanwhile.
        val pc = app.pcs.current.value
        val downloads = pc?.lastState()?.downloads
        // Stopped in the background, it is kept like everything else that is shared then.
        val stopped = app.settings.prefs.value.stopped
        if ((downloads != true || stopped) && intent.action != Intent.ACTION_VIEW) return toClipboard(engine, intent)
        // Another app is asked for the file's name, which can take its time.
        thread(name = "tether-shared", isDaemon = true) {
            val what = runCatching {
                ForDownload.of(intent, engine::mayRead) { ForDownload.nameOf(contentResolver, it) }
            }.getOrNull()
            runOnUiThread {
                if (isFinishing || isDestroyed) return@runOnUiThread
                // What was opened and is nothing for the PC is nothing for the clipboard either.
                when {
                    what == null -> toClipboard(engine, intent)
                    left -> finish()
                    else -> ask(app, engine, what, pc, downloads, stopped)
                }
            }
        }
    }

    /** Android brings nobody back to this window: with it goes the look on the PC. */
    override fun onStop() {
        super.onStop()
        // A screen that switches off is not a person who leaves.
        left = !isChangingConfigurations && getSystemService(PowerManager::class.java).isInteractive
        if (asks && left) finish()
    }

    private fun toClipboard(engine: ClipboardEngine, share: Intent) {
        asks = false
        if (!engine.share(share, release = ::finish)) {
            engine.say(R.string.clip_unreadable)
            finish()
        }
    }

    private fun ask(
        app: TetherApp, engine: ClipboardEngine, what: ForDownload, pc: Pc?, downloads: Boolean?, stopped: Boolean,
    ) {
        asks = true
        val pcName = pc?.repository?.ui?.value?.pcName.orEmpty().ifBlank { "Your PC" }
        val theme = app.settings.prefs.value.theme
        fun clipboard() {
            // Twice pressed is once meant.
            if (asks) toClipboard(engine, ForDownload.asShare(what, intent))
        }
        setContent {
            TetherTheme(theme.colors()) {
                // No pressing through something drawn on top of the question.
                CompositionLocalProvider(LocalSheetGuarded provides true) {
                    var download by remember { mutableStateOf(false) }
                    if (!download || pc == null) {
                        ShareSheet(
                            what, pcName, { download = true }.takeIf { downloads == true && !stopped },
                            clipboard = ::clipboard, close = ::finish,
                            why = when {
                                stopped -> "${StopWords.NOW}."
                                downloads == false -> whyText("off", pcName)
                                else -> "$pcName shows no downloads here."
                            },
                        )
                    } else {
                        AddDownloadSheet(
                            pcName, pc::downloadLook, begin = { begin(it, what) },
                            link = (what as? ForDownload.Link)?.link.orEmpty(),
                            clipboard = ::clipboard,
                            added = { Toast.makeText(app, getString(R.string.download_added, pcName), Toast.LENGTH_SHORT).show() },
                            close = ::finish,
                        )
                    }
                }
            }
        }
    }

    private fun begin(look: DownloadLook, what: ForDownload) = when (what) {
        is ForDownload.Link -> look.link(what.link)
        is ForDownload.Torrent -> look.torrent { ForDownload.read { contentResolver.openInputStream(what.uri) } }
    }
}
