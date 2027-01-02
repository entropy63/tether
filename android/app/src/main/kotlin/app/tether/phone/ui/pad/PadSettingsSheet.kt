package app.tether.phone.ui.pad

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitHorizontalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredHeight
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.input.pointer.changedToUp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.input.pad.ButtonSize
import app.tether.phone.input.pad.GamepadSettings
import app.tether.phone.ui.Choice
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.SwitchKnob
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.ThisDevice
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlin.math.roundToInt

/**
 * The gamepad's settings, over the page and in its window: a window of its own would bring the
 * phone's bars back. [aims]: the phone has a gyroscope. [unseen]: why the PC's screen cannot
 * be shown now; `null` when it can.
 */
@Composable
internal fun PadSettingsSheet(
    settings: GamepadSettings,
    aims: Boolean,
    unseen: String?,
    change: (GamepadSettings) -> Unit,
    close: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LocalColors.current
    val shut by rememberUpdatedState(close)
    BoxWithConstraints(
        Modifier
            .fillMaxSize()
            .background(Color(0xAA000000))
            // Beside the sheet a touch closes it; the buttons below get none of it.
            .pointerInput(Unit) { detectTapGestures { shut() } }
            .then(modifier),
        Alignment.BottomCenter,
    ) {
        val shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp)
        // Two columns as long as the words of both have room.
        val beside = maxWidth >= 640.dp && LocalDensity.current.fontScale <= 1.3f
        Column(
            Modifier
                .padding(horizontal = if (beside) 48.dp else 16.dp)
                .fillMaxWidth()
                // Its lower edge is below that of the phone.
                .offset(y = 1.dp)
                .height(minOf(347.dp, maxHeight - 12.dp))
                .clip(shape)
                .background(colors.window)
                .border(1.dp, colors.line, shape)
                .pointerInput(Unit) { detectTapGestures {} }
                .testTag("gamepad settings"),
        ) {
            Row(
                Modifier.padding(start = 24.dp, end = 12.dp, top = 8.dp).fillMaxWidth().heightIn(min = 52.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Label("Gamepad settings", inter(20f, 700), Modifier.weight(1f).semantics { heading() }, colors.text)
                Box(
                    Modifier
                        .size(48.dp)
                        .clip(RoundedCornerShape(14.dp))
                        .clickable(role = Role.Button, onClick = close)
                        .semantics { contentDescription = "Close" },
                    Alignment.Center,
                ) { Glyph(R.drawable.ic_close, 22.dp, colors.muted) }
            }
            val pages = Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 24.dp)
            if (beside) {
                Row(pages, Arrangement.spacedBy(32.dp)) {
                    Feel(settings, change, Modifier.width(290.dp).padding(top = 12.dp))
                    Switches(settings, aims, unseen, change, Modifier.weight(1f))
                }
            } else {
                Column(pages.padding(bottom = 16.dp)) {
                    Feel(settings, change, Modifier.fillMaxWidth())
                    Switches(settings, aims, unseen, change, Modifier.fillMaxWidth().padding(top = 8.dp))
                }
            }
        }
    }
}

@Composable
private fun Feel(settings: GamepadSettings, change: (GamepadSettings) -> Unit, modifier: Modifier) = Column(modifier) {
    val colors = LocalColors.current
    Label("Button size", inter(14f, 650), Modifier.padding(bottom = 10.dp), colors.text)
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp)) {
        for (each in ButtonSize.entries) {
            val chosen = each == settings.size
            Choice(
                chosen, { change(settings.copy(size = each)) }, Modifier.weight(1f).heightIn(min = 48.dp),
                contentColor = colors.text,
            ) {
                Row(Modifier, Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
                    if (chosen) Glyph(R.drawable.ic_check, 14.dp)
                    TextUpTo { Label(each.name, inter(13f, 650), lines = 1) }
                }
            }
        }
    }
    Row(Modifier.fillMaxWidth().padding(top = 28.dp), verticalAlignment = Alignment.CenterVertically) {
        Label("Stick feel", inter(14f, 650), Modifier.weight(1f), colors.text)
        Label("${settings.feel}%", inter(14f, 700), color = colors.onSelected)
    }
    // A finger has its 48 dp, over the edges of the lines beside it.
    Box(Modifier.fillMaxWidth().height(36.dp), Alignment.Center) {
        FeelSlider(settings.feel) { change(settings.copy(feel = it)) }
    }
    Row(Modifier.fillMaxWidth()) {
        Label("Calm", inter(12f, 450, 1.4f), Modifier.weight(1f), colors.muted)
        Label("Quick", inter(12f, 450, 1.4f), color = colors.muted)
    }
}

@Composable
private fun Switches(
    settings: GamepadSettings, aims: Boolean, unseen: String?, change: (GamepadSettings) -> Unit, modifier: Modifier,
) = Column(modifier) {
    OnOff("Vibrate with the game", null, settings.vibrate) { change(settings.copy(vibrate = it)) }
    Line()
    OnOff("Tick when I press", null, settings.tick) { change(settings.copy(tick = it)) }
    if (aims) {
        Line()
        OnOff("Aim by turning the ${ThisDevice.word}", "Only while LT is held.", settings.aim) { change(settings.copy(aim = it)) }
    }
    Line()
    OnOff("Show the PC’s screen behind the buttons", unseen, settings.behind && unseen == null, unseen == null) {
        change(settings.copy(behind = it))
    }
}

@Composable
private fun Line() = Box(Modifier.fillMaxWidth().height(1.dp).background(LocalColors.current.line))

@Composable
private fun OnOff(title: String, about: String?, on: Boolean, enabled: Boolean = true, change: (Boolean) -> Unit) {
    val colors = LocalColors.current
    Row(
        Modifier
            .fillMaxWidth()
            .toggleable(on, enabled = enabled, role = Role.Switch, onValueChange = change)
            .heightIn(min = 63.dp)
            .padding(vertical = 8.dp),
        Arrangement.spacedBy(14.dp),
        Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Label(title, inter(14f, 650), if (enabled) Modifier else Modifier.alpha(OFF), colors.text)
            if (about != null) Label(about, inter(12f, 450), Modifier.padding(top = 3.dp), colors.muted)
        }
        SwitchKnob(on, if (enabled) Modifier else Modifier.alpha(OFF))
    }
}

/** From calm to quick, in tens. */
@Composable
private fun FeelSlider(percent: Int, onChange: (Int) -> Unit) {
    val colors = LocalColors.current
    val backwards = LocalLayoutDirection.current == LayoutDirection.Rtl
    val now by rememberUpdatedState(percent)
    val change by rememberUpdatedState(onChange)
    val least = GamepadSettings.FEEL_LEAST
    val most = GamepadSettings.FEEL_MOST
    fun set(to: Float) {
        val tens = ((to / 10).roundToInt() * 10).coerceIn(least, most)
        if (tens != now) change(tens)
    }
    Box(
        Modifier
            .fillMaxWidth()
            .requiredHeight(48.dp)
            .testTag("stick feel")
            .semantics {
                contentDescription = "Stick feel"
                stateDescription = "$percent percent"
                progressBarRangeInfo =
                    ProgressBarRangeInfo(percent.toFloat(), least.toFloat()..most.toFloat(), (most - least) / 10 - 1)
                setProgress {
                    set(it)
                    true
                }
            }
            .pointerInput(backwards) {
                fun follow(x: Float) {
                    val at = x / size.width
                    set(least + (most - least) * (if (backwards) 1 - at else at))
                }
                awaitEachGesture {
                    val down = awaitFirstDown()
                    // Up or down scrolls the sheet.
                    val drag = awaitHorizontalTouchSlopOrCancellation(down.id) { finger, _ ->
                        finger.consume()
                        follow(finger.position.x)
                    }
                    if (drag != null) {
                        horizontalDrag(drag.id) {
                            it.consume()
                            follow(it.position.x)
                        }
                    } else {
                        val up = currentEvent.changes.firstOrNull { it.id == down.id && it.changedToUp() }
                        if (up != null && (up.position - down.position).getDistance() <= viewConfiguration.touchSlop) {
                            up.consume()
                            follow(up.position.x)
                        }
                    }
                }
            }
            .drawBehind {
                val half = 4.dp.toPx()
                val part = (percent - least) / (most - least).toFloat()
                fun at(x: Float) = Offset(if (backwards) size.width - x else x, center.y)
                drawLine(colors.raise, at(half), at(size.width - half), half * 2, StrokeCap.Round)
                val knob = (size.width * part).coerceIn(10.dp.toPx(), size.width - 10.dp.toPx())
                drawLine(colors.accent, at(half), at(knob), half * 2, StrokeCap.Round)
                // On the light theme white alone would not be seen.
                if (!colors.dark) drawCircle(colors.accent, 11.5.dp.toPx(), at(knob))
                drawCircle(Color.White, 10.dp.toPx(), at(knob))
            },
    )
}

private const val OFF = 0.45f
