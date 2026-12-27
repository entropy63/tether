package app.tether.phone.ui.screen

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LifecycleStartEffect
import app.tether.phone.input.InputEvent
import app.tether.phone.link.Command
import app.tether.phone.link.ScreenScale
import app.tether.phone.screen.PcScreen
import app.tether.phone.screen.ScreenPrefs
import app.tether.phone.screen.ScreenSession
import app.tether.phone.screen.ScreenUi
import app.tether.phone.screen.VideoDecoder
import app.tether.phone.ui.LyingDown
import app.tether.phone.ui.keys.TouchFeel
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow

/** What the preview needs of the app. */
class ScreenTools(
    val prefs: ScreenPrefs,
    val metered: () -> Boolean,
    val session: (VideoDecoder, ask: String) -> ScreenSession,
) {
    /** The last viewing behind the gamepad: the next one there waits for its end. On the main thread only. */
    internal var behind: Job? = null
}

/**
 * The preview at work: a viewing runs while this is on the screen and the app is in
 * front, and ends with it. [allowed] is the PC's switch: turning it on there starts
 * the picture here. [inline] is off when there is no room for the small picture;
 * what a finger does in full screen goes to [send], and its touchpad has this [feel]
 * and says when the fingers [lifted]. The PC shows its [chosen] screen, `null` for its
 * main one; another is asked for with [choose]. [known] keeps the PC's screens while there
 * is no picture: one that cannot be shown can still be left for another. [p1440]: the PC can
 * send 1440 lines.
 */
@Composable
fun ScreenPreview(
    tools: ScreenTools,
    allowed: Boolean,
    modifier: Modifier = Modifier,
    inline: Boolean = true,
    send: (List<InputEvent>) -> Unit = {},
    scales: List<ScreenScale> = emptyList(),
    run: (Command) -> Unit = {},
    feel: TouchFeel = TouchFeel(),
    lifted: () -> Unit = {},
    chosen: Int? = null,
    choose: (Int) -> Unit = {},
    known: MutableState<List<PcScreen>> = remember { mutableStateOf(emptyList()) },
    p1440: Boolean = false,
    /** It covers the whole phone, or no longer does. */
    onFull: (Boolean) -> Unit = {},
) {
    var metered by remember { mutableStateOf(tools.metered()) }
    // The choice as it is kept, and what this PC is asked for.
    var kept by remember { mutableStateOf(tools.prefs.quality(metered)) }
    val quality = kept.on(p1440)
    // On mobile data only a tap starts it, also after the app was away.
    var tapped by remember { mutableStateOf(!metered) }
    var tries by remember { mutableIntStateOf(0) }
    var settings by remember { mutableStateOf(false) }
    var picking by remember { mutableStateOf(false) }
    var full by remember { mutableStateOf(false) }
    var leaving by remember { mutableStateOf(false) }
    val tellFull by rememberUpdatedState(onFull)
    DisposableEffect(full) {
        tellFull(full)
        onDispose { tellFull(false) }
    }
    var touch by remember { mutableStateOf(tools.prefs.touch) }
    var fill by remember { mutableStateOf(tools.prefs.fill) }
    val decoder = remember { VideoDecoder() }
    var session by remember { mutableStateOf<ScreenSession?>(null) }
    val active = inline || full

    var wasAllowed by remember { mutableStateOf(allowed) }
    LaunchedEffect(allowed) {
        if (allowed && !wasAllowed) tries++
        wasAllowed = allowed
    }
    LifecycleStartEffect(metered, quality, chosen, tapped, tries, active) {
        // The phone may have changed networks since the last look.
        val now = tools.metered()
        if (now != metered) {
            metered = now
            kept = tools.prefs.quality(now)
            tapped = !now
        } else if (tapped && active) {
            session = tools.session(decoder, quality.ask(chosen))
        }
        onStopOrDispose {
            session?.close()
            session = null
        }
    }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { if (metered) tapped = false }
    DisposableEffect(decoder) { onDispose { decoder.release() } }
    // Out of full screen only once the phone has turned back, so the picture stays.
    LaunchedEffect(leaving, inline) {
        if (!leaving) return@LaunchedEffect
        if (!inline) delay(TURNING_MS)
        full = false
        leaving = false
    }

    val none = remember { MutableStateFlow(ScreenUi()) }
    val latest = (session?.ui ?: none).collectAsState()
    // The pointer moves many times a second: only what draws it looks at it.
    val ui by remember(latest) { derivedStateOf { latest.value.copy(pointer = null) } }
    val pointer = { latest.value.pointer }
    val told = ui.info?.screens
    LaunchedEffect(told, known) { if (told != null) known.value = told }
    val screens = told ?: known.value
    // The one in the picture; before there is a picture, the one asked for.
    val shown = screens.firstOrNull { it.id == (ui.info?.screen ?: chosen) }
        ?: screens.firstOrNull { it.primary }
    // While no screens are known, only a PC with one says which scale is meant.
    val scale = if (shown == null) scales.singleOrNull()
    else scales.firstOrNull { it.x == shown.x && it.y == shown.y }
    val pane = PaneUi(ui, quality, waiting = !tapped, scale = scale, screens = screens, shown = shown)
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
    val start: () -> Unit = {
        tapped = true
        tries++
    }
    // The picture need not start again for the one in it, be it without a choice, as the
    // main one is, or because the one chosen was unplugged.
    val show: (Int) -> Unit = { if (it != ui.info?.screen && (it != shown?.id || chosen != null)) choose(it) }
    if (inline && !full) {
        ScreenPane(
            pane, onSurface, start,
            settings = { settings = true },
            modifier = modifier,
            fullScreen = { full = true },
            run = run,
            pick = { picking = true },
            pointer = pointer,
        )
    }
    if (full) {
        if (!leaving) LyingDown()
        FullScreen(
            pane, touch, fill, onSurface,
            FullActions(
                send = send,
                start = start,
                touchMode = {
                    touch = it
                    tools.prefs.touch = it
                },
                settings = { settings = true },
                screen = show,
                fill = {
                    fill = it
                    tools.prefs.fill = it
                },
                exit = { leaving = true },
                feel = feel,
                lifted = lifted,
            ),
            pointer,
        )
    }
    if (settings) {
        PreviewSettingsSheet(
            quality, metered,
            onQuality = {
                // Without another height picked, the one kept stays, be it one this PC cannot send.
                kept = if (it.height == quality.height) it.copy(height = kept.height) else it
                tools.prefs.save(metered, kept)
            },
            onDismiss = { settings = false },
            scale = scale,
            p1440 = p1440,
            run = run,
        )
    }
    // Unplugged meanwhile: nothing to choose from.
    LaunchedEffect(screens.size > 1) { if (screens.size < 2) picking = false }
    if (picking && screens.size > 1) {
        ScreenPickerSheet(screens, shown?.id, {
            show(it)
            picking = false
        }) { picking = false }
    }
}

/** About the time the phone takes to turn its screen. */
private const val TURNING_MS = 700L
