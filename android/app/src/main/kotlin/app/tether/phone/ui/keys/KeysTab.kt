package app.tether.phone.ui.keys

import android.content.Context
import android.net.wifi.WifiManager
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.statusBars
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.LifecycleStartEffect
import app.tether.phone.input.InputSession
import app.tether.phone.input.InputUi
import app.tether.phone.input.TouchpadPrefs
import app.tether.phone.link.Command
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Phase
import app.tether.phone.screen.PcScreen
import app.tether.phone.ui.screen.ScreenPreview
import app.tether.phone.ui.screen.ScreenTools
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow

/**
 * The input session for as long as the tab is on the screen and the PC is there:
 * opened when it shows, closed (letting go of everything) when it goes.
 */
@Composable
fun KeysTab(
    link: LinkUi,
    newSession: () -> InputSession,
    /** Something was lost on the way: the link had better look at the PC again. */
    lostLink: () -> Unit,
    modifier: Modifier = Modifier,
    screen: ScreenTools? = null,
    run: (Command) -> Unit = {},
    /** The rows are being moved, resized and hidden. */
    arranging: Boolean = false,
    arrange: (Boolean) -> Unit = {},
) {
    val state = link.state.takeIf { link.phase == Phase.Online }
    val online = state?.input == true
    var session by remember { mutableStateOf<InputSession?>(null) }
    LifecycleStartEffect(online) {
        if (online) session = newSession()
        onStopOrDispose {
            session?.close()
            session = null
        }
    }
    // Pulling down the notifications, say: nothing stays held.
    LifecycleResumeEffect(session) {
        onPauseOrDispose { session?.releaseAll() }
    }
    LowLatencyWifi()

    val none = remember { MutableStateFlow(InputUi()) }
    val input by (session?.ui ?: none).collectAsState()
    var lost by remember { mutableIntStateOf(0) }
    var notice by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(session) {
        session?.lost?.collect {
            lost++
            notice = "Did not reach the PC."
            lostLink()
        }
    }
    LaunchedEffect(notice, lost) {
        if (notice != null) {
            delay(4_000)
            notice = null
        }
    }

    val canShow = state?.screen != null
    var showScreen by remember { mutableStateOf(screen?.prefs?.on == true) }
    // Both hold for as long as this page is open on the same PC; then the main screen again.
    var shownScreen by remember(link.pcName) { mutableStateOf<Int?>(null) }
    val knownScreens = remember(link.pcName) { mutableStateOf(emptyList<PcScreen>()) }

    val context = LocalContext.current
    val prefs = remember { TouchpadPrefs(context) }
    var pad by remember { mutableStateOf(prefs.read()) }
    var tuning by rememberSaveable { mutableStateOf(false) }
    val canSmooth = state?.smooth == true
    SideEffect { session?.smooth = pad.smooth && canSmooth }

    val feel = remember(session, state?.modifiers, state?.middle, pad.sensitivity) {
        TouchFeel(
            pad.sensitivity / 100f, session?.zoom?.takeIf { state?.modifiers == true }, state?.middle == true,
        )
    }

    LaunchedEffect(arranging, session) { if (arranging) session?.releaseAll() }
    if (arranging) {
        ArrangeScreen(
            pad.layout, uprightRoom(),
            done = {
                pad = pad.copy(layout = it)
                prefs.save(pad)
                arrange(false)
            },
            cancel = { arrange(false) },
            modifier = modifier,
        )
        return
    }

    KeysScreen(
        KeysUi(
            pcName = link.pcName,
            enabled = online,
            needsUpdate = state != null && !state.input,
            blocked = input.blocked,
            notice = notice,
            lost = lost,
            modifiers = state?.modifiers == true,
            mods = input.mods,
            screen = showScreen.takeIf { screen != null && canShow },
            oldForSmooth = state != null && !canSmooth,
        ),
        send = { session?.send(it) },
        actions = KeysActions(
            tap = { session?.tap(it) },
            start = { session?.start() },
            lifted = { session?.lifted() },
            screen = {
                showScreen = !showScreen
                screen?.prefs?.on = showScreen
            },
        ),
        modifier = modifier,
        preview = screen?.let { tools ->
            { inline ->
                ScreenPreview(
                    tools,
                    allowed = state?.screen == true,
                    inline = inline,
                    send = { session?.send(it) },
                    scales = state?.scales.orEmpty(),
                    run = run,
                    feel = feel,
                    lifted = { session?.lifted() },
                    chosen = shownScreen,
                    choose = { shownScreen = it },
                    known = knownScreens,
                    p1440 = state?.p1440 == true,
                )
            }
        },
        feel = feel,
        settings = pad,
        tuning = tuning,
        tune = TuneActions(
            toggle = {
                // Out of sight, a toggle would turn a trial tap into Ctrl+click.
                if (!tuning) session?.togglesOff()
                tuning = !tuning
            },
            change = {
                pad = it
                prefs.save(it)
            },
            arrange = { arrange(true) },
        ),
    )
}

/** What the rows of "Keys & mouse" have when the phone is upright and nothing else is shown, in dp. */
@Composable
internal fun uprightRoom(): Float {
    val density = LocalDensity.current
    val sides = LocalLayoutDirection.current
    val window = LocalWindowInfo.current.containerSize
    val camera = WindowInsets.displayCutout
    val buttons = WindowInsets.navigationBars
    // Lying down, the camera and Android's buttons may be at the sides.
    val top = maxOf(
        WindowInsets.statusBars.getTop(density), camera.getTop(density),
        maxOf(camera.getLeft(density, sides), camera.getRight(density, sides)),
    )
    val bottom = maxOf(
        buttons.getBottom(density), camera.getBottom(density),
        maxOf(buttons.getLeft(density, sides), buttons.getRight(density, sides)),
    )
    return (maxOf(window.width, window.height) - top - bottom) / density.density - AROUND_THE_ROWS
}

/** The header, the page's own edges and the bottom bar. */
private const val AROUND_THE_ROWS = 156f

/** Wi-Fi power saving adds a delay to every move; off while this is on the screen. */
@Composable
private fun LowLatencyWifi() {
    val context = LocalContext.current.applicationContext
    LifecycleStartEffect(context) {
        val lock = runCatching {
            (context.getSystemService(Context.WIFI_SERVICE) as WifiManager)
                .createWifiLock(WifiManager.WIFI_MODE_FULL_LOW_LATENCY, "tether:input")
                .apply { acquire() }
        }.getOrNull()
        onStopOrDispose { lock?.takeIf { it.isHeld }?.release() }
    }
}
