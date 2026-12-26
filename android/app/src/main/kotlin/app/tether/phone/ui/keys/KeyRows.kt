package app.tether.phone.ui.keys

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.absolutePadding
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.layout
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
import app.tether.phone.R
import app.tether.phone.input.AirTouch
import app.tether.phone.input.InputEvent
import app.tether.phone.input.Latch
import app.tether.phone.input.MouseButton
import app.tether.phone.input.PcKey
import app.tether.phone.input.PcModifier
import app.tether.phone.input.Touchpad
import app.tether.phone.input.Wheel
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherColors
import app.tether.phone.ui.theme.inter
import kotlin.math.abs
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The touch area, with the scroll strip and what there is to say on it. */
@Composable
internal fun Pad(
    enabled: Boolean,
    feel: TouchFeel,
    strip: Strip,
    /** And whether it is Windows that refuses. */
    message: Pair<String, Boolean>?,
    act: (List<InputEvent>) -> Unit,
    /** `null` on a phone without a gyroscope. */
    air: AirUi? = null,
    /** The settings are beside it. */
    tuning: Boolean = false,
    lifted: () -> Unit,
) {
    val colors = LocalColors.current
    val scope = rememberCoroutineScope()
    val haptic = LocalHapticFeedback.current
    val currentAct by rememberUpdatedState(act)
    val currentLifted by rememberUpdatedState(lifted)
    val currentFeel by rememberUpdatedState(feel)
    val mouse = air?.mouse
    val place = remember { Place() }
    val density = LocalDensity.current.density
    /** Where the circle is drawn, for the fingers. */
    val circle = remember { arrayOfNulls<Round>(1) }
    val touchpad = remember(mouse, density) {
        val pad = Touchpad(
            out = { if (mouse?.passes(it) != false) currentAct(listOf(it)) },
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
        if (mouse == null) return@remember pad
        AirTouch(mouse, pad) { x, y ->
            val from = place.inRoot
            mouse.on && circle[0]?.holds(x - from.x / density, y - from.y / density) == true
        }
    }
    val showing = air?.on == true
    val shape = RoundedCornerShape(22.dp)
    Box(Modifier.fillMaxSize()) {
        Box(
            Modifier
                .fillMaxSize()
                .clip(shape)
                .background(colors.card)
                .dots(colors)
                .border(1.dp, colors.line, shape),
        ) {
            WhatFits(
                extra = 0, spread = false,
                Modifier
                    .fillMaxSize()
                    .testTag("touchpad")
                    .semantics { contentDescription = "Touchpad" }
                    .then(
                        if (enabled) {
                            place.modifier.pointerInput(touchpad) { fingers(touchpad, place) { currentLifted() } }
                        } else {
                            Modifier
                        },
                    )
                    .padding(vertical = 4.dp),
            ) {
                if (!showing) {
                    Box(Modifier.padding(bottom = 8.dp)) { Glyph(R.drawable.ic_mouse, 30.dp, colors.muted) }
                    Label(
                        "Drag to move.\nTap to click.", inter(13.5f, 450, 1.5f),
                        color = colors.muted, align = TextAlign.Center,
                    )
                }
            }
            if (air != null && showing) {
                val moving by air.mouse.moving.collectAsState()
                AirCircle(air, moving, enabled, strip, tuning, act) { circle[0] = it }
            }
            // Left is left also on a phone that reads from right to left.
            val (left, right) = AbsoluteAlignment.CenterLeft to AbsoluteAlignment.CenterRight
            when (strip) {
                Strip.Left -> ScrollStrip(enabled, act, lifted, Modifier.align(left), onLeft = true)
                Strip.Right -> ScrollStrip(enabled, act, lifted, Modifier.align(right), onLeft = false)
                Strip.Off -> Unit
            }
        }
        // Not clipped with the area: when that is too short for it, it goes on over what is below.
        if (message != null) Banner(message.first, message.second, strip)
    }
}

/**
 * One under the other, in the middle or [spread] from top to bottom. The area can be low:
 * nothing is drawn in part. First the child [extra] goes, then all of them.
 */
@Composable
private fun WhatFits(extra: Int, spread: Boolean, modifier: Modifier, content: @Composable () -> Unit) {
    Layout(content, modifier) { all, constraints ->
        val (wide, high) = constraints.maxWidth to constraints.maxHeight
        val measured = all.map { it.measure(Constraints(maxWidth = wide)) }
        val shown = listOf(measured, measured.filterIndexed { i, _ -> i != extra }, emptyList())
            .first { some -> some.sumOf { it.height } <= high }
        val spare = high - shown.sumOf { it.height }
        layout(wide, high) {
            var y = if (spread) 0 else spare / 2
            for (each in shown) {
                each.place((wide - each.width) / 2, y)
                y += each.height + if (spread && shown.size > 1) spare / (shown.size - 1) else 0
            }
        }
    }
}

/** The pattern of the touch area. */
internal fun Modifier.dots(colors: TetherColors): Modifier = drawBehind {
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

@Composable
private fun Banner(message: String, warning: Boolean, strip: Strip) {
    val colors = LocalColors.current
    Box(
        Modifier
            .fillMaxWidth()
            .wrapContentHeight(Alignment.Top, unbounded = true)
            // Clear of the scroll strip.
            .absolutePadding(
                left = if (strip == Strip.Left) 48.dp else 10.dp, top = 10.dp,
                right = if (strip == Strip.Right) 48.dp else 10.dp,
            )
            .clip(RoundedCornerShape(12.dp))
            .background(if (warning) colors.warnFill else colors.text)
            .padding(horizontal = 14.dp, vertical = 12.dp)
            .testTag("banner"),
    ) { Label(message, inter(13f, 600, 1.35f), color = if (warning) colors.warn else colors.window) }
}

/** Drag to scroll; a tap on an arrow is one notch. Drawn narrow, touched wider. */
@Composable
internal fun ScrollStrip(
    enabled: Boolean,
    act: (List<InputEvent>) -> Unit,
    lifted: () -> Unit,
    modifier: Modifier,
    onLeft: Boolean,
) {
    val colors = LocalColors.current
    val currentAct by rememberUpdatedState(act)
    val currentLifted by rememberUpdatedState(lifted)
    val wheel = remember { Wheel() }
    val place = remember { Place() }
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
                    place.modifier.pointerInput(Unit) {
                        awaitEachGesture {
                            val down = awaitFirstDown()
                            down.consume()
                            wheel.reset()
                            var last = place.inRoot.y + down.position.y
                            var travelled = 0f
                            while (true) {
                                val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                                change.consume()
                                val y = place.inRoot.y + change.position.y
                                val dy = (y - last) / density
                                last = y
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
            .absolutePadding(left = if (onLeft) 10.dp else 8.dp, right = if (onLeft) 8.dp else 10.dp),
    ) {
        BoxWithConstraints {
            // On a low area it needs all the height there is.
            val low = maxHeight < 116.dp
            WhatFits(
                extra = 1, spread = true,
                Modifier
                    .fillMaxSize()
                    .padding(vertical = if (low) 8.dp else 16.dp)
                    .clip(RoundedCornerShape(15.dp))
                    .background(colors.raise)
                    .padding(vertical = if (low) 4.dp else 8.dp),
            ) {
                Glyph(R.drawable.ic_up, 16.dp, colors.muted)
                Label("Scroll", inter(11f, 600), Modifier.turned(), colors.muted, lines = 1)
                Glyph(R.drawable.ic_down, 16.dp, colors.muted)
            }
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

@Composable
internal fun ClicksRow(enabled: Boolean, act: (List<InputEvent>) -> Unit) {
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        HoldButton("Left click", MouseButton.Left, enabled, act, Modifier.weight(1f))
        HoldButton("Right click", MouseButton.Right, enabled, act, Modifier.weight(1f))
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
internal fun ModifiersRow(ui: KeysUi, tap: (PcModifier) -> Unit) {
    if (ui.modifiers) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            PcModifier.entries.forEach { each ->
                Toggle(each, ui.mods[each] ?: Latch.Off, ui.enabled, Modifier.weight(1f)) { tap(each) }
            }
        }
        return
    }
    Box(Modifier.fillMaxWidth().height(TOGGLE_HEIGHT), Alignment.Center) {
        TextUpTo {
            Label(
                "Update Tether on the PC for Ctrl, Win, Alt and Shift.",
                inter(12f, 550, 1.3f), color = LocalColors.current.muted, align = TextAlign.Center, lines = 2,
            )
        }
    }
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

@Composable
internal fun KeysRow(ui: KeysUi, act: (List<InputEvent>) -> Unit, start: () -> Unit) {
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        if (ui.modifiers) {
            KeyButton(
                "Start", ui.enabled, Modifier.weight(1f).semantics { contentDescription = "Start menu" }, start,
            )
        }
        listOf("Esc" to PcKey.Escape, "Tab" to PcKey.Tab, "Enter" to PcKey.Enter, "Delete" to PcKey.Delete)
            .forEach { (label, key) ->
                KeyButton(label, ui.enabled, Modifier.weight(1f)) { act(listOf(InputEvent.Key(key))) }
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

@Composable
internal fun KeyboardRow(enabled: Boolean, typing: Boolean, onClick: () -> Unit) {
    Button(
        onClick, Modifier.fillMaxWidth().height(56.dp), kind = ButtonKind.Primary, enabled = enabled, radius = 16.dp,
    ) {
        Glyph(R.drawable.ic_keyboard, 22.dp)
        Label(if (typing) "Hide keyboard" else "Show keyboard", inter(15f, 800), lines = 1)
    }
}
