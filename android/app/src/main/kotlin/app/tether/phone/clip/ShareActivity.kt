package app.tether.phone.clip

import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import app.tether.phone.R
import app.tether.phone.TetherApp
import app.tether.phone.link.DownloadLook
import app.tether.phone.ui.downloads.AddDownloadSheet
import app.tether.phone.ui.downloads.ShareSheet
import app.tether.phone.ui.theme.TetherTheme
import app.tether.phone.ui.theme.colors
import kotlin.concurrent.thread

/**
 * "Share" to Tether. It shows nothing but a short message, and stays just long enough
 * to open what was shared: the permission to read it ends with this window. Only a link or a torrent
 * that the PC could download brings up a question first.
 */
class ShareActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val app = application as TetherApp
        val engine = app.clipboard as? ClipboardEngine
        // Recreated or without anything to keep: nothing to do a second time.
        if (engine == null || savedInstanceState != null) return finish()
        engine.ensureService()
        val pc = app.repository.ui.value
        if ((pc.state ?: pc.lastState)?.downloads != true) return toClipboard(engine, ForDownload.opened(intent))
        // Another app is asked for the file's name, which can take its time.
        thread(name = "tether-shared", isDaemon = true) {
            val what = runCatching {
                ForDownload.of(intent, engine::mayRead) { ForDownload.nameOf(contentResolver, it) }
            }.getOrNull()
            runOnUiThread {
                if (isFinishing || isDestroyed) return@runOnUiThread
                if (what == null) toClipboard(engine, ForDownload.opened(intent))
                else ask(app, engine, what, pc.pcName.ifBlank { "Your PC" })
            }
        }
    }

    private fun toClipboard(engine: ClipboardEngine, share: Intent) {
        if (!engine.share(share, release = ::finish)) {
            engine.say(R.string.clip_unreadable)
            finish()
        }
    }

    private fun ask(app: TetherApp, engine: ClipboardEngine, what: ForDownload, pcName: String) {
        // No pressing through something drawn on top of the question.
        window.decorView.filterTouchesWhenObscured = true
        val theme = app.settings.prefs.value.theme
        fun clipboard() = toClipboard(engine, ForDownload.asShare(what, intent))
        setContent {
            TetherTheme(theme.colors()) {
                var download by remember { mutableStateOf(false) }
                if (!download) {
                    ShareSheet(what, pcName, download = { download = true }, clipboard = ::clipboard, close = ::finish)
                } else {
                    AddDownloadSheet(
                        pcName, app::downloadLook, begin = { begin(it, what) },
                        link = (what as? ForDownload.Link)?.link.orEmpty(),
                        clipboard = ::clipboard,
                        added = { Toast.makeText(app, getString(R.string.download_added, pcName), Toast.LENGTH_SHORT).show() },
                        close = ::finish,
                    )
                }
            }
        }
    }

    private fun begin(look: DownloadLook, what: ForDownload) = when (what) {
        is ForDownload.Link -> look.link(what.link)
        is ForDownload.Torrent -> look.torrent { ForDownload.read { contentResolver.openInputStream(what.uri) } }
    }
}
