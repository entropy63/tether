package app.tether.phone.ui.keys

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.offset
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.zIndex
import app.tether.phone.R
import app.tether.phone.input.Fingers
import app.tether.phone.input.InputEvent
import app.tether.phone.input.Latch
import app.tether.phone.input.PadSettings
import app.tether.phone.input.PcModifier
import app.tether.phone.input.Zoom
import app.tether.phone.link.Blocked
import app.tether.phone.ui.Dot
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.HEADER_HIGH
import app.tether.phone.ui.HEADER_UNDER
import app.tether.phone.ui.Label
import app.tether.phone.ui.LocalBottomCover
import app.tether.phone.ui.LocalPcInBar
import app.tether.phone.ui.LocalRoom
import app.tether.phone.ui.PAGE_TITLE
import app.tether.phone.ui.PageHeader
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.ThisDevice
import app.tether.phone.ui.Tile
import app.tether.phone.ui.headerChip
import app.tether.phone.ui.keyboardOpen
import app.tether.phone.ui.keyboardVisible
import app.tether.phone.ui.phoneKeyboard
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import app.tether.phone.ui.touchAround
import kotlin.math.roundToInt

data class KeysUi(
    val pcName: String,
    /** The PC is there and takes input. */
    val enabled: Boolean,
    /** It is there, but its Tether is too old for this. */
    val needsUpdate: Boolean = false,
    val blocked: Blocked? = null,
    val notice: String? = null,
    /** Goes up each time something did not reach the PC. */
    val lost: Int = 0,
    /** The PC can hold Ctrl, Win, Alt and Shift. */
    val modifiers: Boolean = false,
    /** The toggles that are on. */
    val mods: Map<PcModifier, Latch> = emptyMap(),
    /** The screen preview is on; `null` when this PC cannot show its screen. */
    val screen: Boolean? = null,
    /** The PC is there and too old to smooth the pointer. */
    val oldForSmooth: Boolean = false,
    /** What this phone does reaches administrator windows too. */
    val adminWindows: Boolean = false,
)

/** What the shield says to those who cannot see it. */
internal const val ADMIN_WINDOWS = "Administrator windows can be controlled"

/** What the toggles and the Start key ask for, and when a finger left the pad. */
class KeysActions(
    val tap: (PcModifier) -> Unit = {},
    val start: () -> Unit = {},
    val lifted: () -> Unit = {},
    val screen: () -> Unit = {},
)

/** How the touch area answers a finger. */
class TouchFeel(
    /** 1 is the usual way. */
    val sensitivity: Float = 1f,
    /** `null` when this PC cannot zoom. */
    val zoom: Zoom? = null,
    /** Whether this PC has a middle button. */
    val middle: Boolean = false,
)

fun blockedMessage(blocked: Blocked): String = when (blocked) {
    Blocked.AdminWindow -> "Windows doesn't allow this on administrator windows"
    Blocked.LockScreen -> "Windows doesn't allow this on the lock screen"
}

private const val FADED = 0.42f

/** How far everything on the page is from the phone's edges, except the picture of the PC. */
internal val KEYS_SIDES = 14.dp

internal val NEEDS_UPDATE get() = "Update Tether on the PC to use this ${ThisDevice.word} as its mouse and keyboard."

/** "Keys": the phone as the PC's touchpad, air mouse and keyboard. */
@Composable
fun KeysScreen(
    ui: KeysUi,
    send: (List<InputEvent>) -> Unit,
    modifier: Modifier = Modifier,
    actions: KeysActions = KeysActions(),
    /**
     * The picture of the PC, above the pad while [KeysUi.screen] is on. Not inline
     * (the phone is lying down) it shows nothing there, but its full screen stays.
     */
    preview: (@Composable (inline: Boolean) -> Unit)? = null,
    feel: TouchFeel = TouchFeel(),
    settings: PadSettings = PadSettings(),
    /** Touchpad settings is open: only the touch area is beside it. */
    tuning: Boolean = false,
    tune: TuneActions = TuneActions(),
    /** `null` on a phone without a gyroscope: nothing of it is shown. */
    air: AirUi? = null,
) {
    val context = LocalContext.current
    val field = remember { TypingField(context) }
    val currentSend by rememberUpdatedState(send)
    val held by rememberUpdatedState(ui.mods.isNotEmpty())
    field.onTyped = {
        currentSend(it)
        // What went as a shortcut is not text on the PC, so it is not kept here either.
        if (held) field.post(field::clear)
    }
    val lifted by rememberUpdatedState(actions.lifted)
    // The letters of a shortcut are easiest to find on an English keyboard.
    LaunchedEffect(held) { field.latin(held) }

    // A click or a key may move the caret on the PC: the keyboard starts afresh.
    fun act(events: List<InputEvent>) {
        if (events.any { it is InputEvent.Click || it is InputEvent.Button || it is InputEvent.Key }) field.clear()
        air?.mouse?.let { events.forEach(it::heard) }
        currentSend(events)
    }
    SideEffect { air?.mouse?.out = { act(listOf(it)) } }
    // What the PC has of the typing is unknown after a failure.
    LaunchedEffect(ui.lost) { field.clear() }
    // The keyboard does not outlive the screen it types from.
    DisposableEffect(field) { onDispose { field.hide() } }
    BackHandler(tuning) { tune.toggle() }
    LaunchedEffect(tuning) { if (tuning) field.hide() }

    // Nothing here scrolls, so the pad and the buttons stay clear of the bar.
    val cover = LocalBottomCover.current
    val sides = Modifier.padding(horizontal = KEYS_SIDES)
    val typing = keyboardOpen()
    // Also one that takes no room, as it floats or is a thin strip: the button hides that too.
    val visible = keyboardVisible()
    // The top bar is there or not, at once: only the page's way up or down for it is soft. Android's
    // setting for less movement makes that none.
    val bar = animateFloatAsState(if (typing) 0f else 1f, tween(150), label = "top bar")
    val barHigh = remember { IntArray(1) }
    ReaderStays(typing)
    Column(modifier.fillMaxSize().clearOfKeyboard().padding(top = 6.dp, bottom = 8.dp + cover)) {
        if (!typing) {
            Box(
                Modifier
                    .testTag(TOP_BAR)
                    .onSizeChanged { barHigh[0] = it.height }
                    .graphicsLayer { alpha = bar.value },
            ) {
                Header(ui, preview != null, actions.screen, tuning, tune.toggle, air, sides)
            }
        }
        if (ui.needsUpdate && !tuning) {
            Tile(sides.fillMaxWidth()) {
                Label(NEEDS_UPDATE, inter(14f, 550, 1.4f))
            }
        } else {
            val message = (ui.blocked?.let(::blockedMessage) ?: ui.notice)?.let { it to (ui.blocked != null) }
            val layout = settings.layout
            val upright = LocalRoom.current.upright
            // Beside a picture the pad of a phone lying down would be left no room. A tablet has it.
            val high = upright || windowHigh() >= HIGH
            // While tuning, the picture is off, but not forgotten: its choices are there when it comes back.
            val inline = high && !tuning
            val picture = preview.takeIf { ui.screen == true }
            val shared = picture != null && inline
            val rowsHigh = layout.under(if (shared) layout.first(typing) else layout.shown(typing), typing)
            // On a tablet lying down the rows are beside the area, and it is as high as they are.
            val lying = shared && !upright
            // For a picture as wide as the phone the area gives way further than for a row.
            val least = if (lying) maxOf(rowsHigh, LYING_AREA) else if (shared) PadLayout.SMALLEST else PadLayout.ROOMY
            val under = if (lying) 0f else rowsHigh
            val soft = Modifier.offset { IntOffset(0, ((bar.value - if (typing) 0f else 1f) * barHigh[0]).roundToInt()) }
            WithPreview(picture, under.dp, least.dp, inline, Modifier.weight(1f).then(soft)) { inner ->
                BoxWithConstraints(inner.then(sides).alpha(if (ui.enabled || tuning) 1f else FADED)) {
                    // Lying down, a hidden row does not put the area back on top of the others.
                    val rows = if (upright) under else layout.under(PadRow.entries)
                    val short = maxHeight.value - rows < least
                    // Then the touch area is beside the rows; beside the settings whenever the phone lies down.
                    val beside = maxWidth >= 480.dp && (lying || short || tuning && !upright)
                    val fitted = if (beside || tuning) Fitted(listOf(PadRow.Pad), maxHeight.value)
                    else layout.fit(
                        maxHeight.value, if (typing && shared) PadLayout.LEAST_HEIGHT.toFloat() else least, typing,
                    )
                    val side = if (beside) layout.side(typing) else emptyList()
                    val carrier = if (typing) layout.carrier(if (beside) layout.shown(true) else fitted.rows) else null
                    val wide = if (beside) SIDE else maxWidth
                    val row = @Composable { which: PadRow ->
                        val hide = if (which == carrier) field::hide else null
                        when (which) {
                            PadRow.Pad -> Pad(ui.enabled, feel, layout.strip, message, ::act, air, tuning) { lifted() }
                            PadRow.Clicks -> ClicksRow(ui.enabled, wide, hide, ::act)
                            PadRow.Modifiers -> ModifiersRow(ui, wide, hide, actions.tap)
                            PadRow.Keys -> KeysRow(ui, ::act, wide, hide) {
                                field.clear()
                                actions.start()
                            }
                            PadRow.Keyboard -> KeyboardRow(ui.enabled, visible, bar = !typing) {
                                if (visible) field.hide() else field.show()
                            }
                        }
                    }
                    val most = (maxHeight - PadLayout.LEAST_HEIGHT.dp - 10.dp).coerceAtLeast(LEAST_PANEL)
                    val panel = @Composable { at: Modifier ->
                        if (air?.on == true) AirPanel(air.settings, air.change, tune.toggle, at)
                        else TouchpadPanel(ui, settings, tune, beside, at)
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Column(Modifier.weight(1f)) {
                            fitted.rows.forEachIndexed { i, each ->
                                if (i > 0) Spacer(Modifier.height(gap(fitted.rows[i - 1], each).dp))
                                // Keeps what a finger holds the same one, wherever it goes.
                                key(each) {
                                    if (each == PadRow.Pad) {
                                        // Above the rows: a long message goes on over them. The weight has it
                                        // measured last, so that pixels lost to rounding are its own and not the
                                        // last row's. The settings below it are not faded with it.
                                        Box(
                                            Modifier
                                                .zIndex(1f)
                                                .weight(1f, fill = false)
                                                .fillMaxWidth()
                                                .height(fitted.pad.dp)
                                                .alpha(if (tuning && !ui.enabled) FADED else 1f),
                                        ) { row(each) }
                                    } else {
                                        row(each)
                                    }
                                }
                            }
                            if (tuning && !beside) {
                                Spacer(Modifier.height(10.dp))
                                panel(Modifier.fillMaxWidth().heightIn(max = most))
                            }
                        }
                        if (tuning) {
                            if (beside) panel(Modifier.width(320.dp).fillMaxHeight())
                        } else if (side.isNotEmpty()) {
                            // From its top again when the keyboard comes: there is the key that hides it.
                            val scroll = key(typing) { rememberScrollState() }
                            Column(
                                Modifier.width(SIDE).fillMaxHeight().verticalScroll(scroll),
                                verticalArrangement = Arrangement.spacedBy(8.dp),
                            ) { side.forEach { key(it) { row(it) } } }
                        }
                    }
                }
            }
        }
        // There, but not seen: the keyboard writes into it.
        AndroidView({ field }, Modifier.size(1.dp).graphicsLayer { alpha = 0f })
    }
    LaunchedEffect(ui.enabled) { if (!ui.enabled) field.hide() }
}

/** Touchpad settings gets no less than this: its title and some of what scrolls under it. */
private val LEAST_PANEL = 120.dp

/** So high is a window with room for the picture above the rows also when it is wider than high. */
private val HIGH = 600.dp

/** What the touch area keeps there, if its rows do not need more. */
private const val LYING_AREA = 200f

/** How wide the rows are when they stand beside the touch area. */
private val SIDE = 280.dp

private const val TOP_BAR = "top bar"

/**
 * While the phone's keyboard slides, the page has from the start (and to the end) the height that it has
 * with the keyboard all there. So nothing on it moves meanwhile, and nothing is measured again.
 */
@Composable
private fun Modifier.clearOfKeyboard(): Modifier {
    val keyboard = phoneKeyboard()
    // What the page around this one keeps free already.
    val around = WindowInsets.safeDrawing
    return layout { measurable, constraints ->
        val rest = (keyboard.high(this) - around.getBottom(this)).coerceIn(0, constraints.maxHeight)
        val page = measurable.measure(constraints.offset(vertical = -rest))
        layout(page.width, page.height + rest) { page.place(0, 0) }
    }
}

/**
 * When the page changes for the phone's keyboard, a screen reader that was on something that goes is
 * led on: from the top bar to the touch area, from one button of the keyboard to the other.
 */
@Composable
private fun ReaderStays(typing: Boolean) {
    val view = LocalView.current
    val reader = remember(view) { Reader(view) }
    // Looked for while what goes is still there.
    val next = remember(typing) {
        when {
            typing && reader.isOn(TOP_BAR) -> "touchpad"
            reader.isOn(KEYBOARD_BUTTON) -> KEYBOARD_BUTTON
            else -> null
        }
    }
    LaunchedEffect(typing) {
        if (next == null) return@LaunchedEffect
        // Once the new page is in place.
        withFrameNanos {}
        withFrameNanos {}
        reader.goTo(next)
    }
}

/** The picture gets no less than this, even with the phone's keyboard up. */
private val SMALLEST_PREVIEW = 110.dp

/** [content] with [preview] above it. The rows and [least] of the pad come first: the picture gets what is left. */
@Composable
private fun WithPreview(
    preview: (@Composable (Boolean) -> Unit)?,
    /** What the rows take, without the pad. */
    under: Dp,
    /** What the pad keeps. */
    least: Dp,
    inline: Boolean,
    modifier: Modifier,
    content: @Composable (Modifier) -> Unit,
) {
    if (preview == null) return content(modifier)
    BoxWithConstraints(modifier) {
        val most = with(LocalDensity.current) {
            // In whole pixels: a part of one too few, and [PadLayout.fit] would have a row go.
            var kept = (under + least).roundToPx()
            while (kept.toDp() - under < least) kept++
            (constraints.maxHeight - kept - 10.dp.roundToPx()).toDp().coerceAtLeast(SMALLEST_PREVIEW)
        }
        Column {
            Box(Modifier.heightIn(max = most)) { preview(inline) }
            if (inline) Spacer(Modifier.height(10.dp))
            content(Modifier.weight(1f))
        }
    }
}

@Composable
private fun Header(
    ui: KeysUi,
    /** Its button may come and go with the PC. */
    preview: Boolean,
    toggleScreen: () -> Unit,
    tuning: Boolean,
    toggleTuning: () -> Unit,
    air: AirUi?,
    modifier: Modifier,
) {
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current.density
    val title = remember(measurer, density) {
        (measurer.measure(TITLE, PAGE_TITLE, density = Density(density)).size.width / density).dp
    }
    BoxWithConstraints(modifier) {
        // The title is always whole, and the PC's name gives way. On a narrow phone the text is
        // also a little smaller, so that something is left of the name; else only its dot stays.
        // The screen button counts also while the PC is away: the title must not change its size with it.
        fun room(buttons: Int) = maxWidth - 8.dp - 12.dp - (HEADER_HIGH + HEADER_GAP) * buttons - 31.dp
        val others = if (air == null) 1 else 2
        val shown = if (ui.screen == null) others else others + 1
        val most = (room(if (preview) others + 1 else shown) / (title + SHORT_NAME)).coerceIn(0.8f, 1.3f)
        TextUpTo(most) {
            val shield = if (ui.adminWindows) SHIELD + CHIP_GAP else 0.dp
            val named = room(shown) - shield - title * minOf(LocalDensity.current.fontScale, most) >= 24.dp
            HeaderRow(ui, named, toggleScreen, tuning, toggleTuning, air)
        }
    }
}

private const val TITLE = "Keys"
private val HEADER_GAP = 8.dp
/** Between the dot, the PC's name and the shield. */
private val CHIP_GAP = 7.dp
private val SHIELD = 15.dp
private val LOW_WINDOW = 320.dp

private val HEADER_SHAPE = RoundedCornerShape(12.dp)

/** About what "My-PC" takes. */
private val SHORT_NAME = 46.dp

@Composable
private fun windowHigh(): Dp = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.height.toDp() }

@Composable
private fun HeaderRow(
    ui: KeysUi,
    named: Boolean,
    toggleScreen: () -> Unit,
    tuning: Boolean,
    toggleTuning: () -> Unit,
    air: AirUi?,
) {
    val colors = LocalColors.current
    // In a window this low, 4 dp more or less is a row more or less: only what a finger needs is left free.
    val low = windowHigh() < LOW_WINDOW
    PageHeader(gap = HEADER_GAP, under = if (low) HEADER_UNDER / 2 else HEADER_UNDER) {
        Label(TITLE, PAGE_TITLE, Modifier.padding(end = 4.dp).testTag("title"), lines = 1)
        val inBar = LocalPcInBar.current
        Box(Modifier.weight(1f), Alignment.CenterEnd) {
            if (inBar) {
                if (ui.adminWindows) Glyph(R.drawable.ic_shield, SHIELD, colors.accent, ADMIN_WINDOWS)
            } else Row(
                Modifier
                    .headerChip(colors.card)
                    .then(if (named) Modifier else Modifier.semantics { contentDescription = ui.pcName }),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(CHIP_GAP),
            ) {
                Dot(if (ui.enabled || ui.needsUpdate) colors.ok else colors.muted)
                // The name gives way, the shield never does.
                if (named) Label(ui.pcName, inter(12.5f, 650), Modifier.weight(1f, fill = false), colors.muted, lines = 1)
                if (ui.adminWindows) Glyph(R.drawable.ic_shield, SHIELD, colors.accent, ADMIN_WINDOWS)
            }
        }
        if (air != null) {
            HeaderButton(
                R.drawable.ic_air, 20.dp, "Air mouse",
                fill = if (air.on) colors.selected else colors.card,
                ink = if (air.on) colors.onSelected else colors.text,
                { Modifier.toggleable(air.on, it, null, role = Role.Switch, onValueChange = air.switch) },
                edge = if (air.on) colors.accent else Color.Transparent,
            )
        }
        ui.screen?.let { on ->
            HeaderButton(
                R.drawable.ic_monitor, 18.dp, "Show the PC's screen",
                fill = if (on) colors.accent else colors.card,
                ink = if (on) colors.onAccent else colors.text,
                { touches ->
                    Modifier.toggleable(on, touches, null, enabled = !tuning, role = Role.Switch) { toggleScreen() }
                },
                // While tuning there is no picture for it to show or hide.
                faded = tuning,
            )
        }
        // Beside the air mouse, which is lit already, its settings do not light up as well.
        val lit = tuning && air?.on != true
        HeaderButton(
            R.drawable.ic_tune, 18.dp, if (air?.on == true) "Air mouse settings" else "Touchpad settings",
            fill = if (lit) colors.accent else colors.card,
            ink = if (lit) colors.onAccent else colors.text,
            { touches -> Modifier.toggleable(tuning, touches, null, role = Role.Button) { toggleTuning() } },
        )
    }
}

@Composable
private fun HeaderButton(
    icon: Int,
    size: Dp,
    description: String,
    fill: Color,
    ink: Color,
    /** What a finger on it does; where one is shows on what is drawn. */
    pressed: (MutableInteractionSource) -> Modifier,
    edge: Color = Color.Transparent,
    faded: Boolean = false,
) {
    val touches = remember { MutableInteractionSource() }
    Box(
        Modifier
            .touchAround(sides = true)
            .alpha(if (faded) FADED else 1f)
            .then(pressed(touches))
            .semantics { contentDescription = description }
            .padding(4.dp)
            .size(HEADER_HIGH)
            .clip(HEADER_SHAPE)
            .background(fill)
            .border(1.5.dp, edge, HEADER_SHAPE)
            .indication(touches, LocalIndication.current),
        Alignment.Center,
    ) { Glyph(icon, size, ink) }
}

/** Where something that fingers hold is now: when it moves under them, they have not moved. */
internal class Place {
    private var held: LayoutCoordinates? = null
    val inRoot: Offset get() = held?.takeIf { it.isAttached }?.positionInRoot() ?: Offset.Zero

    /** Directly before the `pointerInput` it is for. Moving recomposes nothing. */
    val modifier = Modifier.onPlaced { held = it }
}

/** The fingers on the pad, in dp, handed to [touchpad]; measured from the root when its [place] may change. */
internal suspend fun PointerInputScope.fingers(touchpad: Fingers, place: Place? = null, lifted: () -> Unit) {
    try {
        awaitPointerEventScope {
            while (true) {
                val event = awaitPointerEvent()
                val from = place?.inRoot ?: Offset.Zero
                for (change in event.changes) {
                    val id = change.id.value
                    val at = change.uptimeMillis
                    val x = (from.x + change.position.x) / density
                    val y = (from.y + change.position.y) / density
                    when {
                        // Consumed before it came here: the system took the gesture away.
                        change.isConsumed -> touchpad.cancel()
                        change.pressed && !change.previousPressed -> touchpad.down(id, x, y, at)
                        !change.pressed && change.previousPressed -> {
                            touchpad.move(id, x, y, at)
                            touchpad.up(id, at)
                        }
                        change.pressed -> touchpad.move(id, x, y, at)
                    }
                    change.consume()
                }
                if (event.changes.none { it.pressed }) lifted()
            }
        }
    } finally {
        touchpad.cancel()
        lifted()
    }
}
