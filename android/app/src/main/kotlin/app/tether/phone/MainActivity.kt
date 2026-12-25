package app.tether.phone

import android.graphics.Color
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.tether.phone.data.ThemeChoice
import app.tether.phone.ui.AppRoot
import app.tether.phone.ui.theme.TetherTheme

class MainActivity : ComponentActivity() {
    private val app get() = application as TetherApp

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            val prefs by app.settings.prefs.collectAsStateWithLifecycle()
            val dark = when (prefs.theme) {
                ThemeChoice.System -> isSystemInDarkTheme()
                ThemeChoice.Dark -> true
                ThemeChoice.Light -> false
            }
            LaunchedEffect(dark) {
                val bars = SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT) { dark }
                enableEdgeToEdge(statusBarStyle = bars, navigationBarStyle = bars)
            }
            TetherTheme(dark) { AppRoot(app) }
        }
    }

    // The link lives exactly as long as the app can be seen.
    override fun onStart() {
        super.onStart()
        app.repository.setVisible(true)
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
        if (hasFocus) app.clipboard.appShown()
    }

    override fun onStop() {
        super.onStop()
        if (!isChangingConfigurations) {
            app.repository.setVisible(false)
            app.historyLock.leftForeground()
        }
    }
}
