package app.tether.phone.camera

import android.Manifest
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.tether.phone.R
import app.tether.phone.TetherApp
import app.tether.phone.link.Answers
import app.tether.phone.ui.Button
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme
import app.tether.phone.ui.theme.dress
import app.tether.phone.ui.theme.inter

/**
 * "Light up the screen" when the camera goes on, over the lock screen. It asks the screen to go on,
 * not to stay on: that goes dark again by itself.
 */
class CameraSignActivity : ComponentActivity() {
    private val camera get() = (application as TetherApp).camera

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setShowWhenLocked(true)
        setTurnScreenOn(true)
        CameraNotices(this).cancelSign()
        val name = (application as TetherApp).store.record()?.let(Answers::pcName)
        setContent {
            val state by camera.state.collectAsStateWithLifecycle()
            LaunchedEffect(state.on) { if (!state.on) finish() }
            LaunchedEffect(Unit) { dress(BlackColors) }
            // Black whatever is chosen: a room may be dark.
            TetherTheme(BlackColors) {
                CameraSign(name ?: "your PC", camera::stop, camera::flip)
            }
        }
    }
}

@Composable
fun CameraSign(pcName: String, stop: () -> Unit, flip: () -> Unit) {
    val colors = LocalColors.current
    Box(Modifier.fillMaxSize().background(colors.window).safeDrawingPadding(), contentAlignment = Alignment.Center) {
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp, vertical = 16.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(22.dp),
        ) {
            Glyph(R.drawable.ic_aperture, 96.dp, colors.accent)
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Label(
                    stringResource(R.string.camera_on), inter(24f, 750), Modifier.semantics { heading() },
                    align = TextAlign.Center, lines = 3,
                )
                Label(
                    stringResource(R.string.camera_on_by, pcName), inter(14f, 450), Modifier.padding(top = 6.dp),
                    colors.muted, TextAlign.Center, lines = 4,
                )
            }
            Row(Modifier.widthIn(max = 268.dp).fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
                for ((text, what) in listOf(R.string.camera_stop to stop, R.string.camera_flip to flip)) {
                    Button(what, Modifier.weight(1f).heightIn(min = 56.dp)) {
                        Label(stringResource(text), inter(15f, 700), align = TextAlign.Center)
                    }
                }
            }
        }
    }
}

/**
 * Nothing to see: Android lets the service have the camera only when it is started while Tether is on
 * the screen. That moment is a tap on the notice, or the one after a restart.
 */
class CameraTapActivity : ComponentActivity() {
    private val camera get() = (application as TetherApp).camera
    private val main = Handler(Looper.getMainLooper())
    private val done = Runnable { finish() }
    private var asked = false
    private val ask = registerForActivityResult(ActivityResultContracts.RequestPermission()) { allowed ->
        if (!allowed) finish()
    }

    override fun onResume() {
        super.onResume()
        if (!camera.switchedOn) return finish()
        if (!camera.allowed()) {
            // Taken away in Android's settings since.
            if (!asked) ask.launch(Manifest.permission.CAMERA)
            asked = true
            return
        }
        CameraService.start(this)
        main.postDelayed(done, GONE_MS)
    }

    override fun onDestroy() {
        main.removeCallbacks(done)
        super.onDestroy()
    }

    private companion object {
        /** The service has to have begun before this window goes. */
        const val GONE_MS = 1_000L
    }
}
