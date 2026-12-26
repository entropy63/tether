package app.tether.phone.ui.keys

import android.content.res.Configuration
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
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
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import app.tether.phone.R
import app.tether.phone.input.InputEvent
import app.tether.phone.input.Latch
import app.tether.phone.input.PcModifier
import app.tether.phone.input.MouseButton
import app.tether.phone.input.PcKey
import app.tether.phone.input.Touchpad
import app.tether.phone.input.Wheel
import app.tether.phone.input.Zoom
import app.tether.phone.link.Blocked
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Dot
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.LocalBottomCover
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.Tile
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlin.math.abs
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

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
)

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

/** "Keys & mouse": the phone as the PC's touchpad and keyboard. */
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
) {
    val colors = LocalColors.current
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
        currentSend(events)
    }
    // What the PC has of the typing is unknown after a failure.
    LaunchedEffect(ui.lost) { field.clear() }
    // The keyboard does not outlive the screen it types from.
    DisposableEffect(field) { onDispose { field.hide() } }

    // Nothing here scrolls, so the pad and the buttons stay clear of the bar.
    val cover = LocalBottomCover.current
    Column(modifier.fillMaxSize().padding(start = 14.dp, end = 14.dp, top = 6.dp, bottom = 8.dp + cover)) {
        Header(ui, actions.screen)
        if (ui.needsUpdate) {
            Tile(Modifier.fillMaxWidth()) {
                Label(
                    "Update Tether on the PC to use this phone as its mouse and keyboard.",
                    inter(14f, 550, 1.4f),
                )
            }
            return@Column
        }
        val typing = WindowInsets.ime.getBottom(LocalDensity.current) > 0
        val message = ui.blocked?.let(::blockedMessage) ?: ui.notice
        // Upright only: lying down, the pad would be left no room.
        val upright = LocalConfiguration.current.orientation != Configuration.ORIENTATION_LANDSCAPE
        WithPreview(preview.takeIf { ui.screen == true }, upright, Modifier.weight(1f)) { inner ->
        BoxWithConstraints(inner.alpha(if (ui.enabled) 1f else FADED)) {
            val clicks = @Composable {
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    HoldButton("Left click", MouseButton.Left, ui.enabled, ::act, Modifier.weight(1f))
                    HoldButton("Right click", MouseButton.Right, ui.enabled, ::act, Modifier.weight(1f))
                }
            }
            val toggles = @Composable {
                if (ui.modifiers) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        PcModifier.entries.forEach { each ->
                            Toggle(each, ui.mods[each] ?: Latch.Off, ui.enabled, Modifier.weight(1f)) {
                                actions.tap(each)
                            }
                        }
                    }
                } else {
                    Box(Modifier.fillMaxWidth().height(TOGGLE_HEIGHT), Alignment.Center) {
                        TextUpTo {
                            Label(
                                "Update Tether on the PC for Ctrl, Win, Alt and Shift.",
                                inter(12f, 550, 1.3f), color = colors.muted, align = TextAlign.Center, lines = 2,
                            )
                        }
                    }
                }
            }
            val keys = @Composable {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (ui.modifiers) {
                        KeyButton("Start", ui.enabled, Modifier.weight(1f).semantics { contentDescription = "Start menu" }) {
                            field.clear()
                            actions.start()
                        }
                    }
                    listOf("Esc" to PcKey.Escape, "Tab" to PcKey.Tab, "Enter" to PcKey.Enter, "Delete" to PcKey.Delete)
                        .forEach { (label, key) ->
                            KeyButton(label, ui.enabled, Modifier.weight(1f)) { act(listOf(InputEvent.Key(key))) }
                        }
                }
            }
            val keyboard = @Composable {
                Button(
                    { if (typing) field.hide() else field.show() },
                    Modifier.fillMaxWidth().height(56.dp),
                    kind = ButtonKind.Primary,
                    enabled = ui.enabled,
                    radius = 16.dp,
                ) {
                    Glyph(R.drawable.ic_keyboard, 22.dp)
                    Label(if (typing) "Hide keyboard" else "Show keyboard", inter(15f, 800), lines = 1)
                }
            }
            val pad = @Composable { Pad(ui.enabled, feel, ::act) { lifted() } }
            // The design's height; less when the keyboard is up or the screen is small.
            val fixed = UNDER_THE_PAD
            val room = maxHeight
            when {
                room >= fixed + 96.dp -> Column {
                    Box(Modifier.fillMaxWidth().height(minOf(330.dp, room - fixed))) { pad() }
                    Spacer(Modifier.height(10.dp))
                    clicks()
                    Spacer(Modifier.height(10.dp))
                    toggles()
                    Spacer(Modifier.height(8.dp))
                    keys()
                    Spacer(Modifier.height(10.dp))
                    keyboard()
                }
                // Landscape: the pad beside the buttons, the keyboard's button first.
                maxWidth >= 480.dp -> Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Box(Modifier.weight(1f).fillMaxHeight()) { pad() }
                    Column(
                        Modifier.width(280.dp).fillMaxHeight().verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        keyboard()
                        toggles()
                        keys()
                        clicks()
                    }
                }
                // Short and narrow (split screen): a tap on the pad clicks, so the click buttons go.
                else -> {
                    // The toggles stay the longest: a shortcut is typed with the keyboard up.
                    val toggleRow = room >= 56.dp + 10.dp + TOGGLE_HEIGHT + 10.dp + 56.dp
                    val keyRow = room >= 56.dp + 10.dp + TOGGLE_HEIGHT + 8.dp + 46.dp + 10.dp + 56.dp
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        Box(Modifier.fillMaxWidth().weight(1f)) { pad() }
                        if (toggleRow) toggles()
                        if (keyRow) keys()
                        keyboard()
                    }
                }
            }
            if (message != null) Banner(message, ui.blocked != null)
        }
        }
        // There, but not seen: the keyboard writes into it.
        AndroidView({ field }, Modifier.size(1.dp).graphicsLayer { alpha = 0f })
    }
    LaunchedEffect(ui.enabled) { if (!ui.enabled) field.hide() }
}

/** Everything under the pad at the design's sizes. */
private val UNDER_THE_PAD get() = 10.dp + 56.dp + 10.dp + TOGGLE_HEIGHT + 8.dp + 46.dp + 10.dp + 56.dp

/** The picture gets no less than this, even with the phone's keyboard up. */
private val SMALLEST_PREVIEW = 110.dp

/** [content] with [preview] above it. The pad and the rows under it come first: the picture gets what is left. */
@Composable
private fun WithPreview(
    preview: (@Composable (Boolean) -> Unit)?,
    inline: Boolean,
    modifier: Modifier,
    content: @Composable (Modifier) -> Unit,
) {
    if (preview == null) return content(modifier)
    BoxWithConstraints(modifier) {
        val most = (maxHeight - UNDER_THE_PAD - 96.dp - 10.dp).coerceAtLeast(SMALLEST_PREVIEW)
        Column {
            Box(Modifier.heightIn(max = most)) { preview(inline) }
            if (inline) Spacer(Modifier.height(10.dp))
            content(Modifier.weight(1f))
        }
    }
}

@Composable
private fun Header(ui: KeysUi, toggleScreen: () -> Unit) {
    // With the screen's switch beside it, very large text would cut the title off.
    if (ui.screen == null) HeaderRow(ui, toggleScreen) else TextUpTo { HeaderRow(ui, toggleScreen) }
}

@Composable
private fun HeaderRow(ui: KeysUi, toggleScreen: () -> Unit) {
    val colors = LocalColors.current
    Row(
        Modifier.fillMaxWidth().padding(start = 4.dp, end = 4.dp, top = 8.dp, bottom = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Label("Keys & mouse", inter(22f, 750), Modifier.weight(1f), lines = 1)
        Row(
            Modifier.clip(RoundedCornerShape(50)).background(colors.card).padding(horizontal = 12.dp, vertical = 7.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(7.dp),
        ) {
            Dot(if (ui.enabled || ui.needsUpdate) colors.ok else colors.muted)
            Label(ui.pcName, inter(12.5f, 650), color = colors.muted, lines = 1)
        }
        ui.screen?.let { on ->
            Box(
                Modifier
                    .size(40.dp)
                    .clip(RoundedCornerShape(12.dp))
                    .background(if (on) colors.accent else colors.card)
                    .toggleable(value = on, role = Role.Switch) { toggleScreen() }
                    .semantics { contentDescription = "Show the PC's screen" },
                Alignment.Center,
            ) { Glyph(R.drawable.ic_monitor, 20.dp, if (on) colors.onAccent else colors.text) }
        }
    }
}

@Composable
private fun Banner(message: String, warning: Boolean) {
    val colors = LocalColors.current
    Box(
        Modifier
            .fillMaxWidth()
            // Clear of the scroll strip.
            .padding(start = 10.dp, top = 10.dp, end = 48.dp)
            .clip(RoundedCornerShape(12.dp))
            .background(if (warning) colors.warnFill else colors.text)
            .padding(horizontal = 14.dp, vertical = 12.dp)
            .testTag("banner"),
    ) { Label(message, inter(13f, 600, 1.35f), color = if (warning) colors.warn else colors.window) }
}

/** The fingers on the pad, in dp, handed to [Touchpad]. */
internal suspend fun PointerInputScope.fingers(touchpad: Touchpad, lifted: () -> Unit) {
    try {
        awaitPointerEventScope {
            while (true) {
                val event = awaitPointerEvent()
                for (change in event.changes) {
                    val id = change.id.value
                    val at = change.uptimeMillis
                    val x = change.position.x / density
                    val y = change.position.y / density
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

@Composable
private fun Pad(enabled: Boolean, feel: TouchFeel, act: (List<InputEvent>) -> Unit, lifted: () -> Unit) {
    val colors = LocalColors.current
    val scope = rememberCoroutineScope()
    val haptic = LocalHapticFeedback.current
    val currentAct by rememberUpdatedState(act)
    val currentLifted by rememberUpdatedState(lifted)
    val currentFeel by rememberUpdatedState(feel)
    val touchpad = remember {
        Touchpad(
            out = { currentAct(listOf(it)) },
            later = { millis, run ->
                val job = scope.launch {
                    delay(millis)
                    run()
                }
                ({ job.cancel() })
            },
            dragStarted = { haptic.performHapticFeedback(HapticFeedbackType.LongPress) },
            sensitivity = { currentFeel.sensitivity },
            zoom = { currentFeel.zoom },
            middle = { currentFeel.middle },
        )
    }
    val shape = RoundedCornerShape(22.dp)
    Box(
        Modifier
            .fillMaxSize()
            .clip(shape)
            .background(colors.card)
            .drawBehind {
                val step = 22.dp.toPx()
                var y = step / 2
                while (y < size.height) {
                    var x = step / 2
                    while (x < size.width) {
                        drawCircle(colors.line, 1.2.dp.toPx(), Offset(x, y))
                        x += step
                    }
                    y += step
                }
            }
            .border(1.dp, colors.line, shape),
    ) {
        Column(
            Modifier
                .fillMaxSize()
                .testTag("touchpad")
                .semantics { contentDescription = "Touchpad" }
                .then(
                    if (enabled) Modifier.pointerInput(touchpad) { fingers(touchpad) { currentLifted() } } else Modifier,
                ),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            Glyph(R.drawable.ic_mouse, 30.dp, colors.muted)
            Label(
                "Drag to move.\nTap to click.", inter(13.5f, 450, 1.5f), Modifier.padding(top = 8.dp),
                colors.muted, TextAlign.Center,
            )
        }
        ScrollStrip(enabled, act, lifted, Modifier.align(Alignment.CenterEnd))
    }
}

/** Drag to scroll; a tap on an arrow is one notch. Drawn narrow, touched wider. */
@Composable
private fun ScrollStrip(
    enabled: Boolean,
    act: (List<InputEvent>) -> Unit,
    lifted: () -> Unit,
    modifier: Modifier,
) {
    val colors = LocalColors.current
    val currentAct by rememberUpdatedState(act)
    val currentLifted by rememberUpdatedState(lifted)
    val wheel = remember { Wheel() }
    Box(
        modifier
            .width(48.dp)
            .fillMaxHeight()
            .testTag("scroll")
            .semantics { contentDescription = "Scroll" }
            .then(
                if (!enabled) {
                    Modifier
                } else {
                    Modifier.pointerInput(Unit) {
                        awaitEachGesture {
                            val down = awaitFirstDown()
                            down.consume()
                            wheel.reset()
                            var last = down.position.y
                            var travelled = 0f
                            while (true) {
                                val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                                change.consume()
                                val dy = (change.position.y - last) / density
                                last = change.position.y
                                travelled += abs(dy)
                                if (travelled > Touchpad.SLOP) wheel.drag(dy)?.let { currentAct(listOf(it)) }
                                if (!change.pressed) break
                            }
                            if (travelled <= Touchpad.SLOP) {
                                val end = 56.dp.toPx()
                                if (down.position.y < end) currentAct(listOf(InputEvent.Scroll(Wheel.NOTCH)))
                                if (down.position.y > size.height - end) {
                                    currentAct(listOf(InputEvent.Scroll(-Wheel.NOTCH)))
                                }
                            }
                            currentLifted()
                        }
                    }
                },
            )
            .padding(start = 8.dp, end = 10.dp, top = 16.dp, bottom = 16.dp),
    ) {
        Column(
            Modifier
                .fillMaxSize()
                .clip(RoundedCornerShape(15.dp))
                .background(colors.raise)
                .padding(vertical = 8.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.SpaceBetween,
        ) {
            Glyph(R.drawable.ic_up, 16.dp, colors.muted)
            Label("Scroll", inter(11f, 600), Modifier.turned(), colors.muted, lines = 1)
            Glyph(R.drawable.ic_down, 16.dp, colors.muted)
        }
    }
}

/** A quarter turn that also takes the turned room. */
private fun Modifier.turned() = layout { measurable, constraints ->
    val text = measurable.measure(constraints.copy(minWidth = 0, maxWidth = Constraints.Infinity))
    layout(text.height, text.width) {
        val shift = (text.width - text.height) / 2
        text.placeWithLayer(-shift, shift) { rotationZ = 90f }
    }
}

/** Down is down for as long as the finger stays on it, so that it can drag. */
@Composable
private fun HoldButton(
    label: String,
    button: MouseButton,
    enabled: Boolean,
    act: (List<InputEvent>) -> Unit,
    modifier: Modifier,
) {
    val colors = LocalColors.current
    val currentAct by rememberUpdatedState(act)
    var pressed by remember { mutableStateOf(false) }
    Box(
        modifier
            .height(56.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(if (pressed) colors.selected else colors.raise)
            .semantics(mergeDescendants = true) {
                role = Role.Button
                if (!enabled) disabled()
                // For a screen reader, which cannot hold.
                onClick {
                    if (enabled) currentAct(listOf(InputEvent.Click(button)))
                    enabled
                }
            }
            .then(
                if (!enabled) {
                    Modifier
                } else {
                    Modifier.pointerInput(button) {
                        awaitEachGesture {
                            awaitFirstDown()
                            pressed = true
                            currentAct(listOf(InputEvent.Button(button, true)))
                            try {
                                // Until the finger lifts, also when it slides off a little.
                                do {
                                    val event = awaitPointerEvent()
                                    event.changes.forEach { it.consume() }
                                } while (event.changes.any { it.pressed })
                            } finally {
                                pressed = false
                                currentAct(listOf(InputEvent.Button(button, false)))
                            }
                        }
                    }
                },
            ),
        contentAlignment = Alignment.Center,
    ) {
        CompositionLocalProvider(LocalContentColor provides if (pressed) colors.onSelected else colors.text) {
            Label(label, inter(14f, 700))
        }
    }
}

@Composable
private fun KeyButton(label: String, enabled: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val colors = LocalColors.current
    Box(
        modifier
            .height(46.dp)
            .clip(RoundedCornerShape(12.dp))
            .background(colors.card)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { TextUpTo { Label(label, inter(13.5f, 700), lines = 1) } }
}

private val TOGGLE_HEIGHT = 50.dp

/**
 * Ctrl, Win, Alt or Shift. On for one time: an outline and "once". Locked: filled, a
 * lock and "locked". So the two are told apart without their colours.
 */
@Composable
private fun Toggle(key: PcModifier, latch: Latch, enabled: Boolean, modifier: Modifier, onTap: () -> Unit) {
    val colors = LocalColors.current
    val haptic = LocalHapticFeedback.current
    val shape = RoundedCornerShape(12.dp)
    val locked = latch == Latch.Locked
    val ink = if (locked) colors.onAccent else colors.text
    LaunchedEffect(locked) { if (locked) haptic.performHapticFeedback(HapticFeedbackType.LongPress) }
    Box(
        modifier
            .height(TOGGLE_HEIGHT)
            .clip(shape)
            .background(if (locked) colors.accent else colors.card)
            .then(if (latch == Latch.Once) Modifier.border(2.dp, colors.accent, shape) else Modifier)
            .clickable(enabled = enabled, role = Role.Button, onClick = onTap)
            .testTag("toggle-${key.wire}")
            .semantics {
                stateDescription = when (latch) {
                    Latch.Off -> "Off"
                    Latch.Once -> "On for the next key"
                    Latch.Locked -> "Locked on"
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        TextUpTo {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Label(key.label, inter(13.5f, 700, 1.15f), color = ink, lines = 1)
                if (latch == Latch.Once) Label("once", inter(10.5f, 650, 1.15f), color = colors.accent, lines = 1)
                if (locked) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                        Glyph(R.drawable.ic_lock, 10.dp, ink)
                        Label("locked", inter(10.5f, 650, 1.15f), color = ink, lines = 1)
                    }
                }
            }
        }
    }
}
