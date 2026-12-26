package app.tether.phone.ui.keys

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitHorizontalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.input.pointer.changedToUp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.input.PadSettings
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.SwitchKnob
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlin.math.roundToInt

/** What Touchpad settings asks for. */
class TuneActions(
    val toggle: () -> Unit = {},
    val change: (PadSettings) -> Unit = {},
    val arrange: () -> Unit = {},
)

// The air mouse's speed goes as far.
private val LEAST = PadSettings.SENSITIVITY.first
private val MOST = PadSettings.SENSITIVITY.last

/** The sensitivity in percent at a [part] of the slider, in steps of ten. */
fun sensitivityAt(part: Float): Int = LEAST + (part.coerceIn(0f, 1f) * (MOST - LEAST) / 10).roundToInt() * 10

/** Not a sheet: the touch area beside it keeps working, so a change is felt at once. */
@Composable
internal fun TouchpadPanel(
    ui: KeysUi,
    settings: PadSettings,
    tune: TuneActions,
    /** It stands beside the touch area, not under it. */
    beside: Boolean,
    modifier: Modifier,
) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(22.dp)
    Column(
        modifier
            .clip(shape)
            .background(colors.window)
            .border(1.dp, colors.line, shape)
            .testTag("touchpad panel"),
    ) {
        PullToClose("Touchpad settings", inter(17f, 750), tune.toggle)
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, bottom = 14.dp),
        ) {
            Label(
                when {
                    ui.enabled -> "Changes work at once. Try them on the touch area${if (beside) "" else " above"}."
                    ui.needsUpdate -> NEEDS_UPDATE
                    else -> "Connect to your PC to try changes here."
                },
                inter(12f, 450, 1.4f), Modifier.padding(top = 2.dp, bottom = 14.dp), colors.muted,
            )
            Row(verticalAlignment = Alignment.CenterVertically) {
                Label("Sensitivity", inter(14f, 650), Modifier.weight(1f))
                Label("${settings.sensitivity}%", inter(14f, 700), color = colors.onSelected)
            }
            PercentSlider("Sensitivity", "sensitivity", settings.sensitivity) { tune.change(settings.copy(sensitivity = it)) }
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Label("Slower, more exact", inter(12f, 450), Modifier.weight(1f), colors.muted)
                Label("Faster", inter(12f, 450), color = colors.muted)
            }
            val canSmooth = !ui.oldForSmooth
            val smooth = settings.smooth && canSmooth
            Setting(
                "Smooth pointer",
                if (canSmooth) "Evens out jumps on a slow connection. The pointer follows a moment later."
                else "Update Tether on the PC to use this.",
                Modifier.padding(top = 14.dp),
                Modifier.toggleable(smooth, enabled = canSmooth, role = Role.Switch) {
                    tune.change(settings.copy(smooth = it))
                },
                enabled = canSmooth,
            ) { SwitchKnob(smooth) }
            Setting(
                "Arrange buttons", "Move, resize or hide the touch area and buttons.",
                Modifier.padding(top = 8.dp),
                Modifier.clickable(role = Role.Button, onClick = tune.arrange),
            ) { Glyph(R.drawable.ic_chevron, 20.dp, colors.text) }
        }
    }
}

/** A card that is touched as a whole, with [end] at its end. */
@Composable
private fun Setting(
    title: String,
    about: String,
    modifier: Modifier,
    touch: Modifier,
    enabled: Boolean = true,
    end: @Composable RowScope.() -> Unit,
) {
    val colors = LocalColors.current
    Row(
        modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .background(colors.card)
            .then(touch)
            .heightIn(min = 56.dp)
            .padding(horizontal = 14.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Label(title, inter(14f, 650), color = if (enabled) colors.text else colors.muted)
            Label(about, inter(12f, 450, 1.35f), Modifier.padding(top = 2.dp), colors.muted)
        }
        end()
    }
}

/** The title with its handle, which does not scroll away: pulled down, it closes the panel. */
@Composable
internal fun PullToClose(title: String, style: TextStyle, close: () -> Unit, under: Dp = 0.dp) {
    val colors = LocalColors.current
    var pulled by remember { mutableFloatStateOf(0f) }
    val enough = with(LocalDensity.current) { 48.dp.toPx() }
    Column(
        Modifier
            .fillMaxWidth()
            .testTag("panel handle")
            .draggable(
                rememberDraggableState { pulled += it }, Orientation.Vertical,
                onDragStarted = { pulled = 0f },
                onDragStopped = { if (pulled > enough) close() },
            )
            .heightIn(min = 48.dp)
            .padding(horizontal = 16.dp),
    ) {
        Box(Modifier.fillMaxWidth().height(26.dp), Alignment.Center) {
            Box(Modifier.size(36.dp, 4.dp).clip(CircleShape).background(colors.line))
        }
        Label(title, style, Modifier.padding(bottom = under))
    }
}

@Composable
internal fun PercentSlider(name: String, tag: String, percent: Int, onChange: (Int) -> Unit) {
    val colors = LocalColors.current
    val backwards = LocalLayoutDirection.current == LayoutDirection.Rtl
    val now by rememberUpdatedState(percent)
    val change by rememberUpdatedState(onChange)
    fun set(part: Float) = sensitivityAt(part).let { if (it != now) change(it) }
    fun part(of: Int) = (of - LEAST) / (MOST - LEAST).toFloat()
    Box(
        Modifier
            .fillMaxWidth()
            .height(48.dp)
            .testTag(tag)
            .semantics {
                contentDescription = name
                stateDescription = "$percent percent"
                progressBarRangeInfo =
                    ProgressBarRangeInfo(percent.toFloat(), LEAST.toFloat()..MOST.toFloat(), (MOST - LEAST) / 10 - 1)
                setProgress {
                    set(part(it.roundToInt()))
                    true
                }
            }
            .pointerInput(backwards) {
                fun follow(x: Float) {
                    val at = (x - KNOB.toPx()) / (size.width - 2 * KNOB.toPx())
                    set(if (backwards) 1 - at else at)
                }
                awaitEachGesture {
                    val down = awaitFirstDown()
                    // Up or down is the panel's, to scroll.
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
                val knob = KNOB.toPx()
                val thick = 6.dp.toPx()
                fun at(x: Float) = Offset(if (backwards) size.width - x else x, center.y)
                fun place(of: Int) = at(knob + (size.width - 2 * knob) * part(of))
                drawLine(colors.raise, at(thick / 2), at(size.width - thick / 2), thick, StrokeCap.Round)
                drawLine(colors.accent, at(thick / 2), place(percent), thick, StrokeCap.Round)
                // Where it starts: today's speed.
                val mark = Offset(0f, 8.dp.toPx())
                drawLine(colors.muted, place(100) - mark, place(100) + mark, 2.dp.toPx())
                drawCircle(colors.accent, knob, place(percent))
                drawCircle(colors.window, knob - 2.dp.toPx(), place(percent))
                drawCircle(colors.accent, knob - 6.dp.toPx(), place(percent))
            },
    )
}

/** Half as wide as the slider's knob. */
private val KNOB = 14.dp
