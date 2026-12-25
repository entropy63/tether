package app.tether.phone.ui.screen

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LifecycleStartEffect
import app.tether.phone.screen.ScreenPrefs
import app.tether.phone.screen.ScreenSession
import app.tether.phone.screen.ScreenUi
import app.tether.phone.screen.VideoDecoder
import kotlinx.coroutines.flow.MutableStateFlow

/** What the preview needs of the app. */
class ScreenTools(
    val prefs: ScreenPrefs,
    val metered: () -> Boolean,
    val session: (VideoDecoder, ask: String) -> ScreenSession,
)

/**
 * The preview at work: a viewing runs while this is on the screen and the app is in
 * front, and ends with it. [allowed] is the PC's switch: turning it on there starts
 * the picture here.
 */
@Composable
fun ScreenPreview(tools: ScreenTools, allowed: Boolean, modifier: Modifier = Modifier) {
    var metered by remember { mutableStateOf(tools.metered()) }
    var quality by remember { mutableStateOf(tools.prefs.quality(metered)) }
    var screen by remember { mutableStateOf<Int?>(null) }
    // On mobile data only a tap starts it, also after the app was away.
    var tapped by remember { mutableStateOf(!metered) }
    var tries by remember { mutableIntStateOf(0) }
    var settings by remember { mutableStateOf(false) }
    val decoder = remember { VideoDecoder() }
    var session by remember { mutableStateOf<ScreenSession?>(null) }

    var wasAllowed by remember { mutableStateOf(allowed) }
    LaunchedEffect(allowed) {
        if (allowed && !wasAllowed) tries++
        wasAllowed = allowed
    }
    LifecycleStartEffect(metered, quality, screen, tapped, tries) {
        // The phone may have changed networks since the last look.
        val now = tools.metered()
        if (now != metered) {
            metered = now
            quality = tools.prefs.quality(now)
            tapped = !now
        } else if (tapped) {
            session = tools.session(decoder, quality.ask(screen))
        }
        onStopOrDispose {
            session?.close()
            session = null
        }
    }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { if (metered) tapped = false }
    DisposableEffect(decoder) { onDispose { decoder.release() } }

    val none = remember { MutableStateFlow(ScreenUi()) }
    val ui by (session?.ui ?: none).collectAsState()
    ScreenPane(
        PaneUi(ui, quality, waiting = !tapped),
        onSurface = {
            decoder.show(it)
            if (it != null) session?.redraw()
        },
        start = {
            tapped = true
            tries++
        },
        settings = { settings = true },
        modifier = modifier,
    )
    if (settings) {
        PreviewSettingsSheet(
            quality, metered, ui.info?.screens.orEmpty(), ui.info?.screen,
            onQuality = {
                quality = it
                tools.prefs.save(metered, it)
            },
            onScreen = { screen = it },
            onDismiss = { settings = false },
        )
    }
}
