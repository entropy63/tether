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
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LifecycleStartEffect
import app.tether.phone.input.InputEvent
import app.tether.phone.link.Command
import app.tether.phone.link.ScreenScale
import app.tether.phone.screen.PcScreen
import app.tether.phone.screen.PcSize
import app.tether.phone.screen.PcSizes
import app.tether.phone.screen.ScreenPhase
import app.tether.phone.screen.ScreenPrefs
import app.tether.phone.screen.ScreenSession
import app.tether.phone.screen.ScreenUi
import app.tether.phone.screen.ShapeNow
import app.tether.phone.screen.VideoDecoder
import app.tether.phone.ui.LyingDown
import app.tether.phone.ui.keys.TouchFeel
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.mapNotNull
import kotlinx.coroutines.launch

/** What the preview needs of the app. */
class ScreenTools(
    val prefs: ScreenPrefs,
    val metered: () -> Boolean,
    /** What a screen of the PC can be set to, `null` for its main one. */
    val sizes: suspend (screen: Int?) -> PcSizes = { PcSizes(why = ShapeNow.Failed) },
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
 * send 1440 lines. [matchShape]: whether its monitor may take the phone's shape in full
 * screen, `null` if it cannot. [canSize]: the same of another resolution, which lasts for as long
 * as this preview is open and shows a picture.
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
    matchShape: Boolean? = null,
    canSize: Boolean? = null,
    /** What this phone does reaches administrator windows too. */
    adminWindows: Boolean = false,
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
    var match by remember { mutableStateOf(tools.prefs.match) }
    // The PC's monitor did not take the phone's shape, or has its own again. It is not asked
    // for once more before the person wants it to.
    var why by remember { mutableStateOf<WhyFit?>(null) }
    val wanted = full && match && matchShape == true
    // Match phone has the say about the PC's screen.
    val matching = wanted && why == null
    // The size chosen for the PC's screen, `null` for as in Windows. Kept nowhere: the next
    // preview, and another screen, begin as in Windows.
    var size by remember(chosen) { mutableStateOf<PcSize?>(null) }
    var whySize by remember(chosen) { mutableStateOf<WhySize?>(null) }
    val decoder = remember { VideoDecoder() }
    var session by remember { mutableStateOf<ScreenSession?>(null) }
    // The viewing that was asked for with the phone's shape.
    var shaped by remember { mutableStateOf<ScreenSession?>(null) }
    // The one that was asked for with another size.
    var sized by remember { mutableStateOf<ScreenSession?>(null) }
    // Kept without the small picture too: in full screen, and while there is no room for it. Another PC
    // begins whole.
    val zoom = remember(known) { PreviewZoom() }
    val active = inline || full
    val context = LocalContext.current

    var wasAllowed by remember { mutableStateOf(allowed) }
    LaunchedEffect(allowed) {
        if (allowed && !wasAllowed) tries++
        wasAllowed = allowed
    }
    val scope = rememberCoroutineScope()
    LifecycleStartEffect(metered, quality, chosen, tapped, tries, active, wanted) {
        val beginning = scope.launch {
            // Back in the app this runs before the page is drawn anew. The link looks for the PC
            // again then, and the preview goes for that moment: a viewing begun here would be
            // closed at once, and one that begins and ends in no time is work for the PC.
            repeat(2) { withFrameNanos {} }
            // The phone may have changed networks since the last look.
            val now = tools.metered()
            if (now != metered) {
                metered = now
                kept = tools.prefs.quality(now)
                tapped = !now
            } else if (tapped && active) {
                val shape = if (wanted && why == null) phoneShape(context) else null
                val other = size.takeIf { shape == null && whySize == null }
                session = tools.session(decoder, quality.ask(chosen, shape, other))
                shaped = session.takeIf { shape != null }
                sized = session.takeIf { other != null }
            }
        }
        onStopOrDispose {
            beginning.cancel()
            session?.close()
            session = null
            shaped = null
            sized = null
        }
    }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) {
        if (metered) tapped = false
        size = null
        whySize = null
    }
    DisposableEffect(decoder) { onDispose { decoder.release() } }
    // Out of full screen only once the phone has turned back, so the picture stays.
    LaunchedEffect(leaving, inline) {
        if (!leaving) return@LaunchedEffect
        if (!inline) delay(TURNING_MS)
        full = false
        leaving = false
    }

    // Another of the PC's screens is another trial.
    var answered by remember(shaped) { mutableStateOf(false) }
    var left by remember(shaped) { mutableIntStateOf(TRIAL_SECONDS) }
    LaunchedEffect(shaped) {
        var was: ShapeNow? = null
        shaped?.ui?.mapNotNull { it.info }?.distinctUntilChanged()?.collect { info ->
            // The PC does not say that it was kept: the picture is the same.
            if (was == ShapeNow.Trial && answered) was = ShapeNow.Matched
            info.trialLeft?.let { left = it }
            whyFit(was, info.shape, timeUp = left <= LAST_SECONDS)?.let {
                why = it
                // Not on trial again by itself the next time.
                if (it == WhyFit.NotKept) tools.prefs.match = false
                // Put back at the PC: the phone does not change it again. Else the size chosen is next.
                if (it == WhyFit.Changed) size = null
                if (size != null) tries++
            }
            was = info.shape
        }
    }
    // Without a picture the PC goes back by itself. What comes after that begins as in Windows,
    // and only what is as short as a turn of the phone, or a link that was gone for a moment, does not.
    val going = active && tapped && allowed
    LaunchedEffect(going) {
        if (!going) {
            delay(SIZE_LASTS_MS)
            size = null
            whySize = null
        }
    }
    // Its switch was turned off. A PC that is only out of reach for a moment changes nothing.
    LaunchedEffect(canSize) {
        if (canSize == false && size != null) {
            size = null
            tries++
        }
    }
    LaunchedEffect(sized) {
        var was: ShapeNow? = null
        sized?.ui?.mapNotNull { it.info }?.distinctUntilChanged()?.collect { info ->
            whySize(was, info.shape)?.let { whySize = it }
            was = info.shape
        }
    }

    val none = remember { MutableStateFlow(ScreenUi()) }
    val latest = (session?.ui ?: none).collectAsState()
    // The pointer moves many times a second: only what draws it looks at it.
    val ui by remember(latest) { derivedStateOf { latest.value.copy(pointer = null) } }
    val pointer = { latest.value.pointer }
    // Someone at the PC wants no more of it.
    LaunchedEffect(ui.phase) { if (ui.phase == ScreenPhase.Stopped) size = null }
    val trial = shaped != null && why == null && !answered && ui.info?.shape == ShapeNow.Trial &&
        (ui.phase == ScreenPhase.Connecting || ui.phase == ScreenPhase.Showing)
    LaunchedEffect(trial) {
        while (trial && left > 1) {
            delay(1_000)
            left--
        }
    }
    val told = ui.info?.screens
    LaunchedEffect(told, known) { if (told != null) known.value = told }
    val screens = told ?: known.value
    // The one in the picture; before there is a picture, the one asked for.
    val shown = screens.firstOrNull { it.id == (ui.info?.screen ?: chosen) }
        ?: screens.firstOrNull { it.primary }
    // While no screens are known, only a PC with one says which scale is meant.
    val scale = if (shown == null) scales.singleOrNull()
    else scales.firstOrNull { it.x == shown.x && it.y == shown.y }
    val pane = PaneUi(ui, quality, waiting = !tapped, scale = scale, screens = screens, shown = shown, adminWindows = adminWindows)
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
            fullScreen = {
                match = tools.prefs.match
                why = null
                full = true
            },
            run = run,
            pick = { picking = true },
            pointer = pointer,
            zoom = zoom,
        )
    }
    if (full) {
        if (!leaving) LyingDown()
        FullScreen(
            pane, touch,
            MatchUi(matchShape, on = wanted && why == null, trial = left.takeIf { trial }, why = why),
            onSurface,
            FullActions(
                send = send,
                start = start,
                touchMode = {
                    touch = it
                    tools.prefs.touch = it
                },
                settings = { settings = true },
                screen = show,
                match = {
                    tools.prefs.match = it
                    // Chosen before, but it did not come to it: once more.
                    if (it && match && why != null) tries++
                    why = null
                    match = it
                },
                keepShape = {
                    run(Command.KeepShape(it))
                    answered = true
                    if (!it) {
                        match = false
                        tools.prefs.match = false
                    }
                },
                exit = { leaving = true },
                feel = feel,
                lifted = lifted,
            ),
            pointer,
            whySize.takeIf { !matching },
        )
    }
    if (settings) {
        // Also known while the picture begins anew: the list stays.
        val screen = shown?.id ?: chosen
        var sizes by remember(screen) { mutableStateOf<PcSizes?>(null) }
        var again by remember { mutableIntStateOf(0) }
        val asks = canSize == true && !matching
        LaunchedEffect(screen, asks, again) { if (asks && sizes == null) sizes = tools.sizes(screen) }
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
            askSizes = {
                sizes = null
                again++
            },
            size = PcSizeUi(
                canSize,
                now = shown?.takeIf { it.width > 0 && it.height > 0 }?.let { PcSize(it.width, it.height) },
                chosen = size, sizes = sizes, matched = matching, why = whySize,
            ),
            onSize = {
                // Also the same once more, if it did not come to it.
                if (it != size.takeIf { whySize == null }) tries++
                whySize = null
                size = it
            },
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

/** A size is dropped this long after the picture: longer than a turn, and before the PC goes back at 3 seconds. */
private const val SIZE_LASTS_MS = 2_000L
