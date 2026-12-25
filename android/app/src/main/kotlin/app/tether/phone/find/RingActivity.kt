package app.tether.phone.find

import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.tether.phone.TetherApp
import app.tether.phone.data.ThemeChoice
import app.tether.phone.link.Answers
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme

/**
 * "Your PC is looking for this phone", over the lock screen. Not exported: only Tether
 * itself and its own notification can open it, or stop the ringing with it.
 */
class RingActivity : ComponentActivity() {
    private val app get() = application as TetherApp

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setShowWhenLocked(true)
        setTurnScreenOn(true)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        val name = app.store.record()?.let(Answers::pcName)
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
            val ringing by app.ringer.ringing.collectAsStateWithLifecycle()
            // Stopped by itself after a minute, or from somewhere else.
            LaunchedEffect(ringing) { if (!ringing) finish() }
            TetherTheme(dark) {
                Box(Modifier.fillMaxSize().background(LocalColors.current.window).safeDrawingPadding()) {
                    // Whoever presses back is holding the phone: it has been found.
                    BackHandler(onBack = ::stop)
                    RingScreen(name ?: "Your PC", ::stop)
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
    }

    override fun onResume() {
        super.onResume()
        when {
            intent.action == STOP -> stop()
            app.ringer.ringing.value -> app.ringer.shown()
            else -> stop()
        }
    }

    private fun stop() {
        // Also puts the volume back if that failed before.
        app.ringer.stopByPerson()
        finish()
    }

    companion object {
        private const val STOP = "app.tether.phone.action.STOP_RINGING"

        fun intent(context: Context): Intent = Intent(context, RingActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

        fun stopIntent(context: Context): Intent = intent(context).setAction(STOP)
    }
}
