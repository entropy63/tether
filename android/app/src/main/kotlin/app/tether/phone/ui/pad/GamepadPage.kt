package app.tether.phone.ui.pad

import android.hardware.display.DisplayManager
import android.os.SystemClock
import android.view.HapticFeedbackConstants
import android.view.InputDevice
import android.view.Surface
import android.view.View
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.keepScreenOn
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LifecycleStartEffect
import app.tether.phone.R
import app.tether.phone.input.Motion
import app.tether.phone.input.pad.Clock
import app.tether.phone.input.pad.GamepadLayout
import app.tether.phone.input.pad.GamepadPrefs
import app.tether.phone.input.pad.PadButton
import app.tether.phone.input.pad.PadLink
import app.tether.phone.input.pad.PadNo
import app.tether.phone.input.pad.PadRumble
import app.tether.phone.input.pad.PadSession
import app.tether.phone.input.pad.PadShake
import app.tether.phone.input.pad.Shaker
import app.tether.phone.input.pad.padKeys
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Immersive
import app.tether.phone.ui.Label
import app.tether.phone.ui.LowLatencyWifi
import app.tether.phone.ui.LyingDown
import app.tether.phone.ui.activity
import app.tether.phone.ui.screen.ScreenTools
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/** What the page works with. None of it does anything before the page is there. */
class GamepadTools(
    val prefs: GamepadPrefs,
    val session: (PadRumble) -> PadSession,
    val shaker: Shaker,
    /** The gyroscope, on a screen that is turned like this. */
    val motion: (rotation: () -> Int) -> Motion,
    val screen: ScreenTools,
    /** Milliseconds, the same as those of touches. */
    val clock: Clock = Clock { SystemClock.uptimeMillis() },
)

/**
 * The phone as a controller, over everything else and lying down. The controller is in the PC
 * only as long as this is seen: whatever way it ends, all of it ends. [may] is whether the PC
 * lets this phone be one, `null` while that is not known; [sees], whether the phone may see
 * the PC's screen, and [p1440] whether in 1440 lines.
 */
@Composable
fun GamepadPage(
    tools: GamepadTools,
    pcName: String,
    may: Boolean?,
    sees: Boolean,
    p1440: Boolean = false,
    leave: () -> Unit,
) {
    LyingDown()
    // Out of reach the PC says nothing: what it said last counts.
    var allowed by remember { mutableStateOf(may) }
    LaunchedEffect(may) { if (may != null) allowed = may }

    var settings by remember { mutableStateOf(tools.prefs.read()) }
    var choosing by remember { mutableStateOf(false) }
    var said by remember { mutableStateOf<Said?>(null) }
    var backBefore by remember { mutableStateOf<Long?>(null) }
    var tries by remember { mutableIntStateOf(0) }
    /** The controller was in: only then the picture may ask for its part of the network. */
    var played by remember { mutableStateOf(false) }

    val shake = remember { PadShake(tools.shaker) }
    val page = remember { arrayOfNulls<View>(1) }
    val motion = remember { tools.motion { page[0]?.display?.rotation ?: Surface.ROTATION_90 } }
    val hands = remember {
        PadHands(
            GamepadLayout.of(824f, 384f, settings.size), tools.clock, motion,
            tick = { if (!shake.shaking) page[0]?.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY) },
            leaveLater = { said = Said("Hold to leave", SHORT_MS) },
            openSettings = { choosing = true },
        )
    }
    // Read here, so that this runs again with every choice.
    val chosen = settings
    SideEffect {
        shake.on = chosen.vibrate
        if (hands.settings != chosen) hands.settings = chosen
    }

    var session by remember { mutableStateOf<PadSession?>(null) }
    LifecycleStartEffect(allowed, tries) {
        hands.woken()
        if (allowed == true) session = tools.session(shake).also { hands.session = it }
        onStopOrDispose {
            hands.cancel()
            hands.session = null
            session?.close()
            session = null
        }
    }
    LifecycleEventEffect(Lifecycle.Event.ON_PAUSE) { hands.cancel() }
    val none = remember { MutableStateFlow(PadLink()) }
    val link by (session?.ui ?: none).collectAsState()
    LaunchedEffect(link.connected) { if (link.connected) played = true }
    val no = if (allowed == false) PadNo.NotAllowed else link.refused
    if (no == null) LowLatencyWifi()
    // Nothing of the page is there to be chosen for.
    LaunchedEffect(no) {
        if (no != null) choosing = false
        if (no == PadNo.Forgotten) leave()
    }

    Dialog(
        onDismissRequest = {
            val now = tools.clock.now()
            val before = backBefore
            when {
                choosing -> choosing = false
                no != null || before != null && now - before < SHORT_MS -> leave()
                else -> {
                    backBefore = now
                    said = Said("Hold the cross to leave", SHORT_MS)
                }
            }
        },
        DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
    ) {
        Immersive()
        val view = LocalView.current
        DisposableEffect(view) {
            page[0] = view
            // Each touch as it comes, and not all of a frame at once.
            view.requestUnbufferedDispatch(InputDevice.SOURCE_CLASS_POINTER)
            onDispose {
                view.requestUnbufferedDispatch(InputDevice.SOURCE_CLASS_NONE)
                page[0] = null
            }
        }
        // The notifications were pulled down, or something else came over it.
        val focused = LocalWindowInfo.current.isWindowFocused
        LaunchedEffect(focused) { if (!focused) hands.cancel() }

        BoxWithConstraints(
            Modifier
                .fillMaxSize()
                .background(LocalColors.current.window)
                .then(if (hands.awake) Modifier.keepScreenOn() else Modifier)
                .systemGestureExclusion(),
        ) {
            if (no != null) {
                Refused(no, pcName, again = { tries++ }, leave)
                return@BoxWithConstraints
            }
            // The phone's screen is still turning: nothing is to jump about meanwhile.
            var turning by remember { mutableStateOf(true) }
            LaunchedEffect(Unit) {
                delay(TURNING_MS)
                turning = false
            }
            if (maxWidth < maxHeight && turning) return@BoxWithConstraints

            val insets = padInsets()
            val density = LocalDensity.current
            val direction = LayoutDirection.Ltr
            val layout = with(density) {
                val left = insets.getLeft(density, direction).toDp().value
                val right = insets.getRight(density, direction).toDp().value
                val top = insets.getTop(density).toDp().value
                val bottom = insets.getBottom(density).toDp().value
                remember(maxWidth, maxHeight, settings.size, left, top, right, bottom) {
                    GamepadLayout.of(maxWidth.value, maxHeight.value, settings.size, left, top, right, bottom)
                }
            }
            SideEffect { hands.laidOut(layout) }
            val behind = settings.behind && sees && played
            if (behind) PadBehind(tools.screen, p1440, stayOn = hands.awake)
            CompositionLocalProvider(LocalLayoutDirection provides direction) {
                Pad(hands, layout, padInk(LocalColors.current, behind), pcName, link, covered = choosing, leave) { choosing = true }
                Notice(layout, said) { said = null }
            }
            if (choosing) {
                PadSettingsSheet(
                    settings,
                    aims = motion.there,
                    unseen = when {
                        !sees -> "Turn on \"Let the phone see this screen\" in Tether on the PC."
                        remember { tools.screen.metered() } -> "Not on mobile data."
                        else -> null
                    },
                    change = {
                        settings = it
                        tools.prefs.save(it)
                    },
                    close = { choosing = false },
                )
            }
        }

        LaunchedEffect(Unit) {
            if (tools.prefs.visited) return@LaunchedEffect
            // Not into the page that says why there is no controller.
            snapshotFlow { played }.first { it }
            tools.prefs.visited = true
            said = Said("Some online games with anti-cheat may refuse a controller like this.", LONG_MS)
        }
        LaunchedEffect(Unit) {
            while (true) {
                val left = SLEEPS_AFTER_MS - (tools.clock.now() - hands.touchedAt)
                if (left > 0 || hands.busy) {
                    delay(maxOf(left, 10_000L))
                } else {
                    hands.awake = false
                    snapshotFlow { hands.awake }.first { it }
                }
            }
        }
        // Turned over from one side to the other, the axes are others.
        val context = LocalContext.current
        if (settings.aim) DisposableEffect(motion) {
            val displays = context.getSystemService(DisplayManager::class.java)
            val listener = object : DisplayManager.DisplayListener {
                override fun onDisplayAdded(id: Int) = Unit
                override fun onDisplayRemoved(id: Int) = Unit
                override fun onDisplayChanged(id: Int) = motion.screenTurned()
            }
            displays?.registerDisplayListener(listener, null)
            onDispose { displays?.unregisterDisplayListener(listener) }
        }
    }
}

/** Something said for a moment over the page. Not equal to the same words said again. */
private class Said(val words: String, val millis: Long)

/** The camera; and Android's bars where they cannot be put away, beside another app. */
@Composable
private fun padInsets(): WindowInsets {
    val several = LocalContext.current.activity()?.isInMultiWindowMode == true
    return if (several) WindowInsets.displayCutout.union(WindowInsets.systemBars) else WindowInsets.displayCutout
}

/** All of the controller. It is composed once: what fingers do is only drawn. */
@Composable
private fun Pad(
    hands: PadHands,
    layout: GamepadLayout,
    ink: PadInk,
    pcName: String,
    link: PadLink,
    /** The settings lie over it. */
    covered: Boolean,
    leave: () -> Unit,
    openSettings: () -> Unit,
) {
    val words = rememberPadWords(layout.scale)
    val shapes = remember(layout) { PadShapes(layout) }
    var ring by remember { mutableFloatStateOf(0f) }
    val left by rememberUpdatedState(leave)
    LaunchedEffect(hands.leaving) {
        ring = 0f
        if (!hands.leaving) return@LaunchedEffect
        // Not an animation: with those switched off on the phone, it would be over at once.
        val from = withFrameNanos { it }
        while (ring < 1f) ring = withFrameNanos { ((it - from) / LEAVE_NANOS).coerceIn(0f, 1f) }
        left()
    }
    Box(Modifier.fillMaxSize().testTag("gamepad").pointerInput(hands) { fingers(hands) }) {
        if (ink.dots != null) Canvas(Modifier.fillMaxSize().graphicsLayer {}) { inUnits(layout) { dots(shapes, ink) } }
        Canvas(Modifier.fillMaxSize()) {
            // This read alone brings every change on the screen.
            if (hands.drawn >= 0 && hands.touch.layout === layout) inUnits(layout) { pad(hands.touch, shapes, words, ink) }
        }
        Box(Modifier.fillMaxSize().graphicsLayer { alpha = if (hands.busy) ASLEEP else 1f }) {
            Middle(layout, ink, pcName, link, { ring })
        }
        if (!covered) Spoken(hands, layout, left, openSettings)
    }
}

/** The PC's name and the two small buttons under it. Fingers on them are the page's business. */
@Composable
private fun BoxScope.Middle(layout: GamepadLayout, ink: PadInk, pcName: String, link: PadLink, ring: () -> Float) {
    val (color, name) = when {
        !link.connected -> ink.theme.warn to "Connecting to $pcName…"
        link.locked -> ink.theme.warn to "$pcName is locked"
        else -> ink.theme.ok to pcName
    }
    InUnits(layout) {
        // Between the D-pad and the right stick: in the middle of the page, unless it is too long for that.
        val from = layout.dpadX + PLATE
        val to = layout.rightStickX - layout.size.stickBase / 2 - 2f
        Box(Modifier.at((from + to) / 2, layout.nameY, to - from, 48f)) {
            Row(
                Modifier
                    .layout { row, constraints ->
                        val placed = row.measure(constraints.copy(minWidth = 0, minHeight = 0))
                        layout(constraints.maxWidth, constraints.maxHeight) {
                            val x = (layout.middle - from).dp.roundToPx() - placed.width / 2
                            placed.place(
                                x.coerceIn(0, maxOf(0, constraints.maxWidth - placed.width)),
                                (constraints.maxHeight - placed.height) / 2,
                            )
                        }
                    }
                    .then(
                        if (ink.chip == null) Modifier
                        else Modifier.clip(RoundedCornerShape(12.dp)).background(ink.chip).padding(10.dp, 4.dp),
                    )
                    .semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
                Arrangement.spacedBy(5.5.dp),
                Alignment.CenterVertically,
            ) {
                Box(Modifier.size(7.dp).clip(RoundedCornerShape(4.dp)).background(color))
                Label(name, inter(12.5f, 650, 1.2f), Modifier.weight(1f, fill = false), ink.quiet, lines = 2)
            }
        }
        for ((x, icon) in listOf(layout.leaveX to R.drawable.ic_close, layout.settingsX to R.drawable.ic_tune)) {
            val shape = RoundedCornerShape(14.dp)
            Box(
                Modifier
                    .at(x, layout.smallY, 48f, 48f)
                    .background(ink.small, shape)
                    .border(1.5.dp, ink.line, shape),
                Alignment.Center,
            ) { Glyph(icon, 20.dp, ink.quiet) }
        }
        Canvas(Modifier.at(layout.leaveX, layout.smallY, 48f, 48f)) {
            if (ring() > 0f) leaveRing(ring(), ink)
        }
    }
}

/** In here a dp is one unit of the drawing, on a small page as well. */
@Composable
private fun InUnits(layout: GamepadLayout, content: @Composable () -> Unit) {
    val density = LocalDensity.current
    CompositionLocalProvider(
        LocalDensity provides Density(density.density * layout.scale, minOf(density.fontScale, MOST_TEXT)),
    ) {
        Box(Modifier.absoluteOffset((layout.left / layout.scale).dp, (layout.top / layout.scale).dp)) { content() }
    }
}

/** Around this middle, in units. */
private fun Modifier.at(x: Float, y: Float, wide: Float, high: Float) =
    absoluteOffset((x - wide / 2).dp, (y - high / 2).dp).size(wide.dp, high.dp)

/** For a screen reader, which has no fingers to hold with: each button by its name, pressed by a double tap. */
@Composable
private fun Spoken(hands: PadHands, layout: GamepadLayout, leave: () -> Unit, openSettings: () -> Unit) {
    val scope = rememberCoroutineScope()
    /** One more with each press: only the last one lets go again. */
    val presses = remember { IntArray(1) }
    @Composable
    fun spot(name: String, x: Float, y: Float, wide: Float, high: Float, press: () -> Unit) = Box(
        Modifier.at(x, y, wide, high).semantics {
            contentDescription = name
            role = Role.Button
            onClick {
                press()
                true
            }
        },
    )
    @Composable
    fun button(name: String, x: Float, y: Float, wide: Float, high: Float, keys: Int) = spot(name, x, y, wide, high) {
        val own = ++presses[0]
        hands.read(keys)
        // Also when these leave the page meanwhile, and the scope with them: from here on it runs to its end.
        scope.launch(start = CoroutineStart.UNDISPATCHED) {
            try {
                delay(READ_MS)
            } finally {
                if (presses[0] == own) hands.read(0)
            }
        }
    }
    fun of(button: Int) = padKeys(button, 0, 0)
    InUnits(layout) {
        val row = GamepadLayout.ROW
        button("L T", layout.ltX, row, 100f, 56f, padKeys(0, 255, 0))
        button("L B", layout.lbX, row, 100f, 56f, of(PadButton.LB))
        button("Back", layout.backX, row, 60f, 44f, of(PadButton.BACK))
        button("Guide", layout.middle, row, 48f, 48f, of(PadButton.GUIDE))
        button("Start", layout.startX, row, 60f, 44f, of(PadButton.START))
        button("R B", layout.rbX, row, 100f, 56f, of(PadButton.RB))
        button("R T", layout.rtX, row, 100f, 56f, padKeys(0, 0, 255))
        val base = layout.size.stickBase
        button("Left stick", layout.leftStickX, layout.leftStickY, base, base, of(PadButton.L3))
        val (dx, dy) = layout.dpadX to layout.dpadY
        button("Up", dx, dy - 44f, 46f, 44f, of(PadButton.UP))
        button("Left", dx - 44f, dy, 44f, 46f, of(PadButton.LEFT))
        button("Right", dx + 44f, dy, 44f, 46f, of(PadButton.RIGHT))
        button("Down", dx, dy + 44f, 46f, 44f, of(PadButton.DOWN))
        spot("Leave", layout.leaveX, layout.smallY, 48f, 48f, leave)
        spot("Gamepad settings", layout.settingsX, layout.smallY, 48f, 48f, openSettings)
        button("Right stick", layout.rightStickX, layout.rightStickY, base, base, of(PadButton.R3))
        val (fx, fy) = layout.faceX to layout.faceY
        val (face, off) = layout.size.face to layout.size.faceOff
        button("Y", fx, fy - off, face, face, of(PadButton.Y))
        button("X", fx - off, fy, face, face, of(PadButton.X))
        button("B", fx + off, fy, face, face, of(PadButton.B))
        button("A", fx, fy + off, face, face, of(PadButton.A))
    }
}

/** A few words between the hands, for as long as they are to be read. */
@Composable
private fun BoxScope.Notice(layout: GamepadLayout, said: Said?, over: () -> Unit) {
    LaunchedEffect(said) {
        if (said == null) return@LaunchedEffect
        delay(said.millis)
        over()
    }
    if (said == null) return
    val colors = LocalColors.current
    InUnits(layout) {
        // Below the upper row and beside the sticks, where no thumb rests.
        Box(Modifier.at(layout.middle, 142f, 340f, 104f), Alignment.Center) {
            Box(
                Modifier
                    .clip(RoundedCornerShape(14.dp))
                    .background(colors.text)
                    .padding(horizontal = 16.dp, vertical = 12.dp)
                    .semantics { liveRegion = LiveRegionMode.Polite },
            ) { Label(said.words, inter(14f, 600, 1.35f), color = colors.window, align = TextAlign.Center) }
        }
    }
}

/** Why there is no controller, on a page without one. */
@Composable
private fun BoxScope.Refused(no: PadNo, pc: String, again: () -> Unit, leave: () -> Unit) {
    val colors = LocalColors.current
    val text = when (no) {
        PadNo.NoDriver -> "$pc needs a driver first. Tether on the PC has the button to its download page."
        PadNo.DriverOff -> "The gamepad driver on $pc is off. Restart $pc, then try again."
        PadNo.DriverOld -> "The gamepad driver on $pc is too old. Tether on the PC has the button to its download page."
        PadNo.Taken -> "Another phone is the gamepad of $pc now."
        PadNo.NotAllowed -> "Tether on $pc runs as administrator. Start it normally, then try again."
        PadNo.Failed -> "The gamepad did not start on $pc. Try again."
        // The page is being left.
        PadNo.Forgotten -> return
    }
    Column(
        Modifier
            .align(Alignment.Center)
            .windowInsetsPadding(padInsets())
            .verticalScroll(rememberScrollState())
            .padding(24.dp)
            .widthIn(max = 440.dp),
        Arrangement.spacedBy(24.dp),
        Alignment.CenterHorizontally,
    ) {
        Label(text, inter(16f, 600, 1.4f), color = colors.text, align = TextAlign.Center)
        Row(Modifier, Arrangement.spacedBy(10.dp)) {
            @Composable
            fun button(words: String, kind: ButtonKind, press: () -> Unit) =
                Button(press, Modifier.widthIn(min = 120.dp).heightIn(min = 48.dp), kind, radius = 14.dp) {
                    Label(words, inter(14f, 700))
                }
            button("Leave", ButtonKind.Secondary, leave)
            if (no == PadNo.Failed) button("Try again", ButtonKind.Primary, again)
        }
    }
}

/** Every finger on the page, in dp. */
internal suspend fun PointerInputScope.fingers(hands: PadHands) {
    try {
        awaitPointerEventScope {
            while (true) {
                val changes = awaitPointerEvent().changes
                // By number: a list's own loop would leave garbage behind with every move.
                for (i in changes.indices) {
                    val change = changes[i]
                    val finger = change.id.value
                    val x = change.position.x / density
                    val y = change.position.y / density
                    when {
                        change.pressed && !change.previousPressed -> hands.down(finger, x, y, change.uptimeMillis)
                        change.pressed -> if (change.positionChanged()) hands.move(finger, x, y)
                        // Lifted by Android and not by the hand: a call, or a swipe home.
                        change.previousPressed && change.isConsumed -> hands.cancel()
                        change.previousPressed -> hands.up(finger, change.uptimeMillis)
                    }
                    change.consume()
                }
            }
        }
    } finally {
        hands.cancel()
    }
}

/** While something is held. */
private const val ASLEEP = 0.35f
/** From the middle of the D-pad to clear of its plate. */
private const val PLATE = 74f

private const val LEAVE_NANOS = 600_000_000f
private const val SHORT_MS = 2_000L
private const val LONG_MS = 8_000L
/** Without a touch the phone's screen may go off after this. */
private const val SLEEPS_AFTER_MS = 10 * 60_000L
/** About the time the phone takes to turn its screen. */
private const val TURNING_MS = 500L
/** How long a button is down that a screen reader presses. */
private const val READ_MS = 100L
