package app.tether.phone.ui.keys

import android.content.Context
import android.content.pm.ActivityInfo
import android.hardware.display.DisplayManager
import android.net.wifi.WifiManager
import android.os.SystemClock
import android.view.Surface
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.statusBars
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.LifecycleStartEffect
import app.tether.phone.input.AirClick
import app.tether.phone.input.AirMouse
import app.tether.phone.input.AirPrefs
import app.tether.phone.input.AirTools
import app.tether.phone.input.AndroidCalls
import app.tether.phone.input.AndroidMotion
import app.tether.phone.input.Calls
import app.tether.phone.input.GivesVolumeKeys
import app.tether.phone.input.InputSession
import app.tether.phone.input.InputUi
import app.tether.phone.input.TouchpadPrefs
import app.tether.phone.input.VolumeButtons
import app.tether.phone.link.Blocked
import app.tether.phone.link.Command
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Phase
import app.tether.phone.screen.PcScreen
import app.tether.phone.ui.KeptDirection
import app.tether.phone.ui.screenDirection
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
    /**
     * The direction the screen had when the air mouse was switched on, as [ActivityInfo] has it; `null` while
     * it is off. Not kept here: it stays on while another tab is open.
     */
    airDirection: Int? = null,
    switchAir: (Int?) -> Unit = {},
    airTools: AirTools = rememberAirTools(),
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

    val airOn = airDirection != null
    val air = remember(airTools) { AirMouse(airTools.motion, SystemClock::uptimeMillis) }
    val none = remember { MutableStateFlow(InputUi()) }
    val input by (session?.ui ?: none).collectAsState()
    var lost by remember { mutableIntStateOf(0) }
    var notice by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(session) {
        session?.lost?.collect {
            lost++
            air.end()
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
    val view = LocalView.current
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

    val airPrefs = remember { AirPrefs(context) }
    var airSettings by remember { mutableStateOf(airPrefs.read()) }
    var fullScreen by remember { mutableStateOf(false) }
    if (airTools.motion.there) {
        SideEffect {
            air.settings = airSettings
            air.on = airOn
        }
        // Rolled in the hand, the phone would turn its screen under the finger, and up would be left.
        if (airDirection != null && !arranging) KeptDirection(airDirection)
        AirLife(
            air, airTools.calls,
            possible = airOn && online && !fullScreen && !arranging,
            blocked = input.blocked,
            volume = airSettings.click == AirClick.Volume && input.connected,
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
                    onFull = { fullScreen = it },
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
        air = if (!airTools.motion.there) null else AirUi(
            air, airOn, airSettings, { switchAir(if (it) view.screenDirection() else null) },
            change = {
                airSettings = it
                airPrefs.save(it)
            },
        ),
    )
}

@Composable
private fun rememberAirTools(): AirTools {
    val context = LocalContext.current
    val view = LocalView.current
    return remember(context, view) {
        AirTools(AndroidMotion(context) { view.display?.rotation ?: Surface.ROTATION_0 }, AndroidCalls(context))
    }
}

/** Everything that ends the air mouse but the person's own finger, and the volume buttons while it has them. */
@Composable
private fun AirLife(
    air: AirMouse,
    calls: Calls,
    /** It is on, and the page is there with a PC that listens. */
    possible: Boolean,
    /** Windows refuses. */
    blocked: Blocked?,
    /** The volume buttons are to click, and the PC answers. */
    volume: Boolean,
) {
    // Also when the page is left.
    DisposableEffect(air, possible) { onDispose { air.end() } }
    LifecycleResumeEffect(air) { onPauseOrDispose { air.end() } }
    // The notifications pulled down, or a sheet of Tether's own.
    val focused = LocalWindowInfo.current.isWindowFocused
    LaunchedEffect(focused, blocked) { if (!focused || blocked != null) air.end() }
    DisposableEffect(air, calls, possible) {
        val unwatch = if (possible) calls.watch(air::end) else null
        onDispose { unwatch?.invoke() }
    }
    val context = LocalContext.current
    DisposableEffect(air, possible) {
        // Not the configuration: from lying on one side to the other that stays the same.
        val screens = context.getSystemService(DisplayManager::class.java)
        val listener = object : DisplayManager.DisplayListener {
            override fun onDisplayChanged(id: Int) = air.screenTurned()
            override fun onDisplayAdded(id: Int) = Unit
            override fun onDisplayRemoved(id: Int) = Unit
        }
        if (possible) screens.registerDisplayListener(listener, null)
        onDispose { screens.unregisterDisplayListener(listener) }
    }

    // While it rings they are for the ringing, as always.
    val taken by rememberUpdatedState { possible && volume && !calls.now }
    val activity = LocalActivity.current as? GivesVolumeKeys
    DisposableEffect(activity, air) {
        val page = VolumeButtons.Page({ taken() }) { air.out(it) }
        activity?.volumeButtons?.page = page
        onDispose { activity?.volumeButtons?.run { if (this.page === page) this.page = null } }
    }
}

/** What the rows of "Keys" have when the phone is upright and nothing else is shown, in dp. */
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
private const val AROUND_THE_ROWS = 148f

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
