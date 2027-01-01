package app.tether.phone.ui.pad

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.lifecycle.compose.LifecycleStartEffect
import app.tether.phone.screen.ScreenPhase
import app.tether.phone.screen.ScreenSession
import app.tether.phone.screen.ScreenUi
import app.tether.phone.screen.VideoDecoder
import app.tether.phone.ui.screen.OnSurface
import app.tether.phone.ui.screen.Picture
import app.tether.phone.ui.screen.Pointer
import app.tether.phone.ui.screen.ScreenTools
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/**
 * The PC's screen behind the buttons, whole: the picture of the preview, with a connection of
 * its own that ends with this. The controller knows nothing of it and never waits for it.
 */
@Composable
internal fun PadBehind(tools: ScreenTools, p1440: Boolean, stayOn: Boolean) {
    val decoder = remember { VideoDecoder() }
    var session by remember { mutableStateOf<ScreenSession?>(null) }
    var tries by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()
    LifecycleStartEffect(tries) {
        val viewing = scope.launch(start = CoroutineStart.UNDISPATCHED) {
            // One that was left while it still connected ends only then: never two at a time.
            tools.behind?.join()
            // Mobile data is only for whoever asks for it, in the preview.
            if (!tools.metered()) {
                val own = tools.session(decoder, tools.prefs.quality(false).on(p1440).ask(null))
                tools.behind = own.work
                session = own
                // Nobody taps on it to try again. Stopped or switched off on the PC, it stays off.
                own.ui.first { it.phase in LOST }
            }
            delay(AGAIN_MS)
            tries++
        }
        onStopOrDispose {
            viewing.cancel()
            session?.close()
            session = null
        }
    }
    DisposableEffect(decoder) { onDispose { decoder.release() } }

    val none = remember { MutableStateFlow(ScreenUi()) }
    val latest = (session?.ui ?: none).collectAsState()
    val shape by remember(latest) {
        derivedStateOf { latest.value.info?.let { it.width.toFloat() / it.height } ?: (16f / 9f) }
    }
    val onSurface = remember(decoder) {
        OnSurface { surface, here ->
            if (here) {
                decoder.show(surface)
                session?.redraw()
            } else {
                decoder.lose(surface)
            }
        }
    }
    BoxWithConstraints(Modifier.fillMaxSize().background(Color.Black), Alignment.Center) {
        val wide = minOf(maxWidth, maxHeight * shape)
        Box(Modifier.size(wide, wide / shape).testTag("behind")) {
            Picture(onSurface, stayOn)
            Pointer { latest.value.pointer }
        }
    }
}

/** Also how often it is looked whether there is more than mobile data again. */
private const val AGAIN_MS = 5_000L
private val LOST = setOf(ScreenPhase.Lost, ScreenPhase.NoPicture, ScreenPhase.NothingToSee)
