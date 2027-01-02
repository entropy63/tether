package app.tether.phone

import android.content.Intent
import android.content.pm.ActivityInfo
import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.tether.phone.clip.Notices
import app.tether.phone.find.RingActivity
import app.tether.phone.input.GivesVolumeKeys
import app.tether.phone.input.VolumeButtons
import app.tether.phone.ui.AppRoot
import app.tether.phone.ui.theme.TetherTheme
import app.tether.phone.ui.theme.colors
import app.tether.phone.ui.theme.dress
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity(), GivesVolumeKeys {
    private val app get() = application as TetherApp
    private var resumeAsked = false
    override val volumeButtons = VolumeButtons()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Android keeps the direction that the full preview or the air mouse asked for when it ends the app
        // behind another one. While the app goes on, a new activity may come of just that direction.
        if (!app.opened) requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        app.opened = true
        if (savedInstanceState == null) {
            resumeAsked = Notices.asksToResume(intent)
            lookForDownloads(intent)
        }
        // Without notifications or "appear on top" no screen comes up by itself when the
        // phone rings: opening Tether then shows the one with the Stop button.
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.RESUMED) {
                app.ringer.ringing.collect { if (it) startActivity(RingActivity.intent(this@MainActivity)) }
            }
        }
        setContent {
            val prefs by app.settings.prefs.collectAsStateWithLifecycle()
            val colors = prefs.theme.colors()
            LaunchedEffect(colors) {
                dress(colors)
                // Three-button navigation would otherwise put a block of its own behind the
                // buttons. The page's fade, or its plain background, is already there.
                window.isNavigationBarContrastEnforced = false
            }
            TetherTheme(colors) { AppRoot(app) }
        }
    }

    // Android changes the sound with what is not taken here.
    override fun onKeyDown(keyCode: Int, event: KeyEvent) =
        volumeButtons.key(event) || super.onKeyDown(keyCode, event)

    override fun onKeyUp(keyCode: Int, event: KeyEvent) =
        volumeButtons.key(event) || super.onKeyUp(keyCode, event)

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        if (Notices.asksToResume(intent)) resumeAsked = true
        lookForDownloads(intent)
    }

    /** The notice was tapped: only the page of the PC it was about is opened. */
    private fun lookForDownloads(intent: Intent) {
        if (!Notices.asksForDownloads(intent)) return
        app.pcs.current.value?.let { if (app.pcs.find(pcOf(intent)) === it) app.downloadsAsked.value = true }
    }

    // The link lives exactly as long as the app can be seen.
    override fun onStart() {
        super.onStart()
        app.pcs.setVisible(true)
    }

    override fun onResume() {
        super.onResume()
        // A permission may have been given or taken in Android's settings meanwhile.
        app.clipboard.refreshAccess()
        // The alarm volume, if it could not be put back after ringing.
        app.ringer.restore()
    }

    // With focus, not before: Android only lets the focused app read the clipboard, and
    // only then asks about log access. A clip already taken is not taken again.
    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus) return app.clipboard.focusLost()
        app.clipboard.appShown()
        app.camera.appShown()
        if (resumeAsked) {
            resumeAsked = false
            app.clipboard.resumeTapped()
        }
    }

    override fun onStop() {
        super.onStop()
        if (!isChangingConfigurations) {
            app.pcs.setVisible(false)
            app.historyLock.leftForeground()
        }
    }
}
