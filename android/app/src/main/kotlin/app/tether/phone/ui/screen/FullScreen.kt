package app.tether.phone.ui.screen

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.ActivityInfo
import android.view.ViewGroup
import android.view.WindowManager
import android.view.accessibility.AccessibilityManager
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsPropertyKey
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import app.tether.phone.R
import app.tether.phone.input.InputEvent
import app.tether.phone.input.TouchPhase
import app.tether.phone.input.Touchpad
import app.tether.phone.screen.PcScreen
import app.tether.phone.screen.ScreenPhase
import app.tether.phone.ui.Choice
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.keys.TouchFeel
import app.tether.phone.ui.keys.TypingField
import app.tether.phone.ui.keys.fingers
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/** What the buttons of the full screen do. */
class FullActions(
    val send: (List<InputEvent>) -> Unit = {},
    /** Try the picture again. */
    val start: () -> Unit = {},
    val touchMode: (Boolean) -> Unit = {},
    val settings: () -> Unit = {},
    /** Show this one of the PC's screens. */
    val screen: (Int) -> Unit = {},
    val fill: (Boolean) -> Unit = {},
    val exit: () -> Unit = {},
    val feel: TouchFeel = TouchFeel(),
    /** The fingers left the touchpad. */
    val lifted: () -> Unit = {},
)

/** The PC's screen over the whole phone, without the system's bars. */
@Composable
fun FullScreen(
    ui: PaneUi,
    touch: Boolean,
    fill: Boolean,
    onSurface: OnSurface,
    actions: FullActions,
    pointer: () -> Pair<Float, Float>? = { ui.screen.pointer },
) {
    Dialog(actions.exit, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        Immersive()
        FullScreenContent(ui, touch, onSurface, actions, fill = fill, pointer = pointer)
    }
}

/**
 * The picture with the buttons at its side. With [touch] a finger on the picture is a
 * finger on the PC; without, the whole screen is a touchpad. With [fill] the picture
 * leaves no bars: it is slid after the [pointer], or by hand while [touch] is on.
 */
@Composable
fun FullScreenContent(
    ui: PaneUi,
    touch: Boolean,
    onSurface: OnSurface,
    actions: FullActions,
    menuAtFirst: Boolean = false,
    fill: Boolean = false,
    pointer: () -> Pair<Float, Float>? = { ui.screen.pointer },
) {
    val context = LocalContext.current
    var menu by remember { mutableStateOf(menuAtFirst) }
    val current by rememberUpdatedState(actions)
    val field = remember { TypingField(context) }
    field.onTyped = { current.send(it) }
    DisposableEffect(field) { onDispose { field.hide() } }

    val scope = rememberCoroutineScope()
    val touchpad = remember {
        Touchpad(
            out = { current.send(listOf(it)) },
            later = { millis, run ->
                val job = scope.launch {
                    delay(millis)
                    run()
                }
                ({ job.cancel() })
            },
            sensitivity = { current.feel.sensitivity },
            zoom = { current.feel.zoom },
            middle = { current.feel.middle },
        )
    }
    val info = ui.screen.info
    val shown = info?.screens?.firstOrNull { it.id == info.screen }
    val shape = when {
        info != null -> info.width.toFloat() / info.height
        // On its way: it will be about this.
        ui.shown != null && ui.shown.width > 0 && ui.shown.height > 0 -> ui.shown.width.toFloat() / ui.shown.height
        else -> 16f / 9f
    }
    // Begins afresh with another screen or another choice. Not with another shape: that is
    // a little different in each quality, as the PC sends even sizes only.
    val slide = remember(ui.shown?.id, fill) { Slide() }
    val seen = ui.screen.phase == ScreenPhase.Showing
    var room by remember { mutableStateOf(IntSize.Zero) }

    Box(Modifier.fillMaxSize().background(Color.Black).imePadding()) {
        val pad = if (touch) Modifier else Modifier.pointerInput(touchpad) { fingers(touchpad) { current.lifted() } }
        val fingers = if (touch && shown != null && shown.width > 0 && shown.height > 0) {
            Modifier.pointerInput(shown) { touches(shown) { current.send(listOf(it)) } }
        } else {
            Modifier
        }
        Layout(
            {
                Box(Modifier.testTag("full picture").then(fingers)) {
                    Picture(onSurface)
                    Pointer(pointer)
                }
            },
            Modifier.fillMaxSize().testTag("full").then(pad).onSizeChanged { room = it },
        ) { pictures, constraints ->
            val view = IntSize(constraints.maxWidth, constraints.maxHeight)
            val (width, height) = pictureSize(view.width.toFloat(), view.height.toFloat(), shape, fill)
            val size = IntSize(width.roundToInt(), height.roundToInt())
            val picture = pictures.single().measure(Constraints.fixed(size.width, size.height))
            // Only this last part runs again when the pointer moves. Not mirrored on phones
            // that are read from right to left.
            layout(view.width, view.height) {
                // By touch the picture stays: it would move away under the finger. Without
                // fill all of it is in view, and it has nowhere to go.
                picture.place(slide.place(view, size, pointer, follow = fill && !touch, seen))
            }
        }
        words(ui.screen.phase)?.let { (message, again) ->
            Box(
                Modifier
                    .align(Alignment.Center)
                    .widthIn(max = 420.dp)
                    .clip(RoundedCornerShape(14.dp))
                    .background(SHADE)
                    .then(if (again) Modifier.clickable(role = Role.Button, onClick = actions.start) else Modifier)
                    .padding(18.dp),
            ) {
                TextUpTo { Label(message, inter(14f, 550, 1.4f), color = Color.White, align = TextAlign.Center) }
            }
        }
        // A touch beside the menu only closes it.
        if (menu) Box(Modifier.fillMaxSize().pointerInput(Unit) { awaitDown { menu = false } })
        Row(Modifier.align(Alignment.TopEnd).padding(EDGE), Arrangement.spacedBy(GAP)) {
            if (menu) Menu(ui, touch, fill, actions) { menu = false }
            SideButtons(
                room = { room },
                shape, fill,
                // Without a picture there is nothing they are in the way of.
                mayFade = !menu && words(ui.screen.phase) == null,
                slide = if (fill && touch) slide::by else null,
            ) { touched ->
                SideButton(R.drawable.ic_more, "Options", menu, touched) { menu = !menu }
                SideButton(R.drawable.ic_keyboard, "Keyboard", false, touched) {
                    menu = false
                    if (field.hasFocus()) {
                        field.hide()
                        field.clearFocus()
                    } else {
                        field.show()
                    }
                }
            }
        }
        // There, but not seen: the keyboard writes into it.
        AndroidView({ field }, Modifier.size(1.dp).graphicsLayer { alpha = 0f })
    }
}

/** For the tests: how clearly something is drawn is not in the semantics. */
internal val Faded = SemanticsPropertyKey<Boolean>("Faded")

private const val FADES_AFTER_MS = 3_000L

/** The side buttons: their size, between them, and from the edges of the phone. */
private val SIDE = 48.dp
private val GAP = 10.dp
private val EDGE = 10.dp

/**
 * The [buttons], and under them the handle that slides the picture, if [slide] is there to
 * be told. Where they lie on the picture they fade when they are not touched for a while.
 */
@Composable
private fun SideButtons(
    room: () -> IntSize,
    shape: Float,
    fill: Boolean,
    mayFade: Boolean,
    slide: ((Offset) -> Unit)?,
    buttons: @Composable (touched: Modifier) -> Unit,
) {
    val density = LocalDensity.current
    val covers by remember(shape, fill, density) {
        derivedStateOf {
            with(density) { onPicture(room().toSize(), shape, fill, (EDGE + SIDE).toPx(), (EDGE + SIDE * 2 + GAP).toPx()) }
        }
    }
    // Above the phone's keyboard three are too many for one column.
    val low by remember(density) {
        derivedStateOf { with(density) { room().height in 1 until (EDGE * 2 + SIDE * 3 + GAP * 2).roundToPx() } }
    }
    /** How many fingers are on them. */
    var held by remember { mutableIntStateOf(0) }
    var touches by remember { mutableIntStateOf(0) }
    val touched = remember {
        Modifier.pointerInput(Unit) {
            var here = 0
            try {
                awaitPointerEventScope {
                    while (true) {
                        val now = awaitPointerEvent(PointerEventPass.Initial).changes.count { it.pressed }
                        if (now > here) touches++
                        held += now - here
                        here = now
                    }
                }
            } finally {
                // The button went from under them.
                held -= here
            }
        }
    }
    var faded by remember { mutableStateOf(false) }
    val fades = mayFade && covers && !screenReader()
    LaunchedEffect(fades) {
        faded = false
        if (!fades) return@LaunchedEffect
        snapshotFlow { touches to held }.collectLatest { (_, held) ->
            faded = false
            if (held > 0) return@collectLatest
            delay(FADES_AFTER_MS)
            faded = true
        }
    }
    val alpha by animateFloatAsState(if (faded) 0.4f else 1f, label = "side buttons")
    Row(
        Modifier
            .testTag("side buttons")
            .semantics { this[Faded] = faded }
            .graphicsLayer { this.alpha = alpha },
        Arrangement.spacedBy(GAP),
    ) {
        if (slide != null && low) SlideHandle(touched, slide)
        Column(verticalArrangement = Arrangement.spacedBy(GAP)) {
            buttons(touched)
            if (slide != null && !low) SlideHandle(touched, slide)
        }
    }
}

/** Whether TalkBack or the like is on: what it reads out should be seen as well. */
@Composable
private fun screenReader(): Boolean {
    val context = LocalContext.current
    val manager = remember(context) { context.getSystemService(AccessibilityManager::class.java) }
    var on by remember(manager) { mutableStateOf(manager.isTouchExplorationEnabled) }
    DisposableEffect(manager) {
        val listener = AccessibilityManager.TouchExplorationStateChangeListener { on = it }
        manager.addTouchExplorationStateChangeListener(listener)
        onDispose { manager.removeTouchExplorationStateChangeListener(listener) }
    }
    return on
}

/** What is dragged on it slides the picture, and never reaches the PC. */
@Composable
private fun SlideHandle(modifier: Modifier, slide: (Offset) -> Unit) {
    val current by rememberUpdatedState(slide)
    Box(
        modifier
            .size(SIDE)
            .clip(RoundedCornerShape(14.dp))
            .background(SHADE)
            .semantics { contentDescription = "Slide the picture" }
            .pointerInput(Unit) {
                detectDragGestures { change, by ->
                    change.consume()
                    current(by)
                }
            },
        Alignment.Center,
    ) { Glyph(R.drawable.ic_move, 22.dp, Color.White) }
}

@Composable
private fun SideButton(icon: Int, description: String, chosen: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val colors = LocalColors.current
    Box(
        modifier
            .size(SIDE)
            .clip(RoundedCornerShape(14.dp))
            .background(if (chosen) colors.accent else SHADE)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description },
        Alignment.Center,
    ) { Glyph(icon, 22.dp, if (chosen) colors.onAccent else Color.White) }
}

@Composable
private fun Menu(ui: PaneUi, touch: Boolean, fill: Boolean, actions: FullActions, close: () -> Unit) {
    val colors = LocalColors.current
    TextUpTo {
        Column(
            Modifier
                .width(300.dp)
                .clip(RoundedCornerShape(18.dp))
                .background(colors.window)
                // Nothing under it is touched through it.
                .pointerInput(Unit) {}
                .verticalScroll(rememberScrollState())
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Label("Touch works as", inter(12.5f, 650), color = colors.muted)
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp)) {
                Choice(!touch, { actions.touchMode(false) }, Modifier.weight(1f)) {
                    Label("Touchpad", inter(13f, 700), lines = 1)
                }
                Choice(touch, { actions.touchMode(true) }, Modifier.weight(1f)) {
                    Label("Touch", inter(13f, 700), lines = 1)
                }
            }
            Label(
                if (touch) "Touch the picture as on a touch screen. Hold for right click."
                else "Slide to move the pointer. Tap to click.",
                inter(12f, 450, 1.4f), color = colors.muted,
            )
            Label("Picture", inter(12.5f, 650), color = colors.muted)
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp)) {
                Choice(!fill, { actions.fill(false) }, Modifier.weight(1f)) { Label("Fit", inter(13f, 700), lines = 1) }
                Choice(fill, { actions.fill(true) }, Modifier.weight(1f)) { Label("Fill", inter(13f, 700), lines = 1) }
            }
            if (ui.screens.size > 1) {
                Label("Screen", inter(12.5f, 650), color = colors.muted)
                val rows = ui.screens.chunked(3)
                rows.forEach { row ->
                    // Three side by side are narrow: a name may take two lines, and all are as high.
                    Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), Arrangement.spacedBy(6.dp)) {
                        row.forEach { each ->
                            Choice(
                                each.id == ui.shown?.id, { actions.screen(each.id) }, Modifier.weight(1f).fillMaxHeight(),
                            ) { Label(each.name, inter(13f, 700), align = TextAlign.Center, lines = 2) }
                        }
                        // A short last row keeps the width of the others.
                        repeat(rows.first().size - row.size) { Spacer(Modifier.weight(1f)) }
                    }
                }
            }
            MenuRow(R.drawable.ic_tune, "Preview settings") {
                close()
                actions.settings()
            }
            MenuRow(R.drawable.ic_fullscreen_exit, "Exit full screen", actions.exit)
        }
    }
}

@Composable
private fun MenuRow(icon: Int, label: String, onClick: () -> Unit) {
    val colors = LocalColors.current
    Row(
        Modifier
            .fillMaxWidth()
            .height(44.dp)
            .clip(RoundedCornerShape(12.dp))
            .background(colors.card)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Glyph(icon, 20.dp, colors.text)
        Label(label, inter(13.5f, 700), lines = 1)
    }
}

private suspend fun PointerInputScope.awaitDown(then: () -> Unit) {
    awaitPointerEventScope {
        while (true) {
            val event = awaitPointerEvent()
            event.changes.forEach { it.consume() }
            if (event.changes.none { it.pressed }) then()
        }
    }
}

/** Every finger on the picture is a finger on [screen] of the PC. */
private suspend fun PointerInputScope.touches(screen: PcScreen, send: (InputEvent) -> Unit) {
    /** Each finger that is down, as last sent. */
    val down = HashMap<PointerId, InputEvent.Touch>()
    fun part(at: Float, of: Int, on: Int) = (at / of * on).toInt().coerceIn(0, on - 1)
    fun here(change: PointerInputChange, id: Int, phase: TouchPhase) = InputEvent.Touch(
        id, phase,
        screen.x + part(change.position.x, size.width, screen.width),
        screen.y + part(change.position.y, size.height, screen.height),
    )
    try {
        awaitPointerEventScope {
            while (true) {
                for (change in awaitPointerEvent().changes) {
                    val last = down[change.id]
                    if (last == null) {
                        if (!change.pressed || change.previousPressed) continue
                        // Ten is as many as the PC takes.
                        val id = (0..9).firstOrNull { n -> down.values.none { it.id == n } } ?: continue
                        down[change.id] = here(change, id, TouchPhase.Down).also(send)
                    } else {
                        val now = here(change, last.id, TouchPhase.Move)
                        if (now.x != last.x || now.y != last.y) {
                            send(now)
                            down[change.id] = now
                        }
                        if (!change.pressed) {
                            send(now.copy(phase = TouchPhase.Up))
                            down.remove(change.id)
                        }
                    }
                    change.consume()
                }
            }
        }
    } finally {
        down.values.forEach { send(it.copy(phase = TouchPhase.Up)) }
    }
}

/** The status and navigation bars are away until swiped for. */
@Composable
private fun Immersive() {
    val view = LocalView.current
    DisposableEffect(view) {
        (view.parent as? DialogWindowProvider)?.window?.let { window ->
            window.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
            window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
            window.attributes = window.attributes.apply {
                layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
            }
            WindowCompat.getInsetsController(window, view).apply {
                systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                hide(WindowInsetsCompat.Type.systemBars())
            }
        }
        onDispose {}
    }
}

private fun Context.activity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.activity()
    else -> null
}

/** The phone is held sideways while this is shown. */
@Composable
internal fun LyingDown() {
    val context = LocalContext.current
    DisposableEffect(context) {
        val activity = context.activity()
        val before = activity?.requestedOrientation ?: ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        activity?.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        onDispose { activity?.requestedOrientation = before }
    }
}
