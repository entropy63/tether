package app.tether.phone.ui.keys

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.keyframes
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.keepScreenOn
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.input.AirClick
import app.tether.phone.input.AirMouse
import app.tether.phone.input.AirMove
import app.tether.phone.input.AirSettings
import app.tether.phone.input.InputEvent
import app.tether.phone.input.MouseButton
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.ThisDevice
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlin.math.abs
import kotlin.math.hypot

/** The air mouse on the page. A phone that has no gyroscope has none of this. */
class AirUi(
    val mouse: AirMouse,
    val on: Boolean,
    val settings: AirSettings,
    val switch: (Boolean) -> Unit = {},
    val change: (AirSettings) -> Unit = {},
)

/** Where the circle is on the touch area, in dp from its top left corner. */
internal data class Round(val x: Float, val y: Float, val wide: Float, val halo: Float) {
    /** A finger has 48 dp of it, however small it is drawn. */
    fun holds(x: Float, y: Float) = hypot(x - this.x, y - this.y) <= maxOf(wide, 48f) / 2

    companion object {
        /** On a touch area of this size. It keeps clear of the scroll strip, and gets smaller with the area. */
        fun on(wide: Float, high: Float, strip: Strip): Round {
            val free = if (strip == Strip.Off) wide else wide - STRIP
            val size = minOf(maxOf(minOf(high - 16, 150f), minOf(high * 0.55f, 176f)), free - 8).coerceAtLeast(48f)
            val halo = minOf(14f, (high - size) / 2 - 2, (free - size) / 2 - 2).coerceAtLeast(0f)
            // A little to the side the strip leaves free, and on a high area a little lower: nearer to the thumb.
            val x = minOf(wide / 2 - (if (strip == Strip.Off) 0f else 15f), free - size / 2 - halo - 2)
            val y = high / 2 + ((high - 270) * 0.18f).coerceIn(0f, 22f)
            return Round(if (strip == Strip.Left) wide - x else x, y, size, halo)
        }

        private const val STRIP = 48f
    }
}

/** What is written in the circle. */
internal data class AirWords(val first: String, val second: String?) {
    companion object {
        fun of(settings: AirSettings, moving: Boolean, tuning: Boolean, loose: Boolean = false): AirWords {
            val hold = settings.move == AirMove.Hold
            return when {
                moving -> AirWords("Moving", if (hold && !loose) "Let go to stop" else "Tap to stop")
                !hold -> AirWords("Tap to start", null)
                // The settings beside it say what clicks.
                else -> AirWords(
                    "Hold and move\nthe ${ThisDevice.word}",
                    "Tap to click".takeIf { settings.click == AirClick.Screen && !tuning },
                )
            }
        }
    }
}

/**
 * The circle that is held, or tapped, for the pointer to follow the phone. It only draws and
 * speaks: its fingers are the touch area's, which knows from [round] which of them are on it.
 */
@Composable
internal fun AirCircle(
    air: AirUi,
    moving: Boolean,
    enabled: Boolean,
    strip: Strip,
    tuning: Boolean,
    act: (List<InputEvent>) -> Unit,
    round: (Round) -> Unit,
) {
    val colors = LocalColors.current
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val at = Round.on(maxWidth.value, maxHeight.value, strip)
        SideEffect { round(at) }
        val words = AirWords.of(air.settings, moving, tuning, air.mouse.loose)
        val pulse = if (moving) pulse() else null
        val ink = if (moving) colors.onSelected else colors.text
        Box(
            Modifier
                .align(AbsoluteAlignment.TopLeft)
                .absoluteOffset((at.x - at.wide / 2).dp, (at.y - at.wide / 2).dp)
                .size(at.wide.dp)
                .then(if (moving) Modifier.keepScreenOn() else Modifier)
                .drawBehind {
                    if (pulse == null) return@drawBehind
                    drawCircle(colors.accent.copy(alpha = 0.16f), size.width / 2 + at.halo.dp.toPx() * pulse.value)
                }
                .background(if (moving) colors.selected else colors.card, CircleShape)
                .border(if (moving) 3.dp else 2.dp, if (moving) colors.accent else colors.line, CircleShape)
                .testTag("air circle")
                .airSemantics(air, moving, enabled, words, act),
            Alignment.Center,
        ) {
            val measurer = rememberTextMeasurer()
            val density = LocalDensity.current
            val icon = (at.wide * 0.2f).coerceIn(22f, 34f)
            val fit = remember(measurer, density, at.wide, words) { fit(measurer, density, at.wide, icon, words) }
            TextUpTo(fit.text) {
                Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
                    Glyph(R.drawable.ic_air, icon.dp, ink)
                    if (fit.first) {
                        Label(words.first, FIRST, Modifier.padding(top = ICON_GAP.dp), ink, TextAlign.Center)
                    }
                    if (fit.second && words.second != null) {
                        Label(
                            words.second, SECOND, Modifier.padding(top = SECOND_GAP.dp),
                            if (moving) colors.onSelected else colors.muted, TextAlign.Center,
                        )
                    }
                }
            }
        }
    }
}

private fun Modifier.airSemantics(
    air: AirUi,
    moving: Boolean,
    enabled: Boolean,
    words: AirWords,
    act: (List<InputEvent>) -> Unit,
) = semantics(mergeDescendants = true) {
    val hold = air.settings.move == AirMove.Hold
    /** A screen reader started it, and no finger holds it. */
    val loose = hold && moving && air.mouse.loose
    role = Role.Button
    // All of it, also when the circle is too small to have it written in it.
    contentDescription = listOfNotNull(
        "Air mouse",
        // That it moves is its state, which is read too.
        words.first.replace('\n', ' ').takeIf { !moving },
        if (loose) "Double tap to stop" else words.second,
    ).joinToString(". ")
    stateDescription = if (moving) "Moving" else "Not moving"
    if (!enabled) {
        disabled()
        return@semantics
    }
    fun turn(): Boolean {
        if (moving) air.mouse.stop() else air.mouse.start(loose = hold)
        return true
    }
    if (hold && !loose && air.settings.click == AirClick.Screen) {
        onClick("Left click") {
            act(listOf(InputEvent.Click(MouseButton.Left)))
            true
        }
    } else {
        onClick(if (moving) "Stop" else "Start") { turn() }
    }
    // For a screen reader, which cannot hold.
    if (hold) customActions = listOf(CustomAccessibilityAction(if (moving) "Stop" else "Start") { turn() })
}

/** How far the ring around the circle reaches, 1 at the most. It stands still when animations are off. */
@Composable
private fun pulse(): State<Float> = rememberInfiniteTransition("moving").animateFloat(
    initialValue = 1f,
    targetValue = 1f,
    animationSpec = infiniteRepeatable(
        keyframes {
            durationMillis = 1_800
            1f at 0 using LinearEasing
            0.55f at 900 using LinearEasing
        },
    ),
    label = "pulse",
)

private val FIRST = inter(14f, 650, 1.35f)
private val SECOND = inter(12f, 450, 1.35f)
private const val ICON_GAP = 6f
private const val SECOND_GAP = 4f

/** Which of the words are written, and how much of the phone's text size they get. */
private class Fit(val text: Float, val first: Boolean, val second: Boolean)

/** The larger the text the better, and both lines rather than very large ones; nothing is cut. */
private fun fit(measurer: TextMeasurer, density: Density, wide: Float, icon: Float, words: AirWords): Fit {
    val most = density.fontScale
    fun scales(least: Float) = generateSequence(most) { it - 0.1f }.takeWhile { it > least } + least
    fun fits(text: Float, second: Boolean): Boolean {
        fun size(of: String, first: Boolean) = measurer
            .measure(of, if (first) FIRST else SECOND, density = Density(density.density, text)).size
            .let { it.width / density.density to it.height / density.density }
        val parts = mutableListOf(icon to icon)
        val (firstWide, firstHigh) = size(words.first, true)
        parts += firstWide to firstHigh + ICON_GAP
        if (second && words.second != null) size(words.second, false).let { (w, h) -> parts += w to h + SECOND_GAP }
        return inRound(parts, wide - 14)
    }
    scales(minOf(most, 1.3f)).firstOrNull { fits(it, second = true) }?.let { return Fit(it, true, true) }
    scales(minOf(most, 1f)).firstOrNull { fits(it, second = false) }?.let { return Fit(it, true, false) }
    return Fit(1f, first = false, second = false)
}

/** Whether [parts], each so wide and so high, fit one under the other in the middle of a circle. */
internal fun inRound(parts: List<Pair<Float, Float>>, wide: Float): Boolean {
    var y = -parts.sumOf { it.second.toDouble() }.toFloat() / 2
    return parts.all { (w, h) ->
        val far = maxOf(abs(y), abs(y + h))
        y += h
        hypot(w / 2, far) <= wide / 2
    }
}
