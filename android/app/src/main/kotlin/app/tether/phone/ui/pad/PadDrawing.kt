package app.tether.phone.ui.pad

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PointMode
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Density
import app.tether.phone.input.pad.GamepadLayout
import app.tether.phone.input.pad.PadButton
import app.tether.phone.input.pad.PadPart
import app.tether.phone.input.pad.PadTouch
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.TetherColors
import app.tether.phone.ui.theme.inter
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.sin

/** The colours of the gamepad: those of the theme, or navy glass over the PC's screen. */
@Immutable
data class PadInk(
    val button: Color,
    /** Back, Start, the ring in the middle and the two small buttons. */
    val small: Color,
    val line: Color,
    val plate: Color,
    val base: Color,
    val baseLine: Color,
    val liveBase: Color,
    val text: Color,
    /** The PC's name and the two small icons. */
    val quiet: Color,
    val dip: Color,
    /** `null`: without dots. */
    val dots: Color?,
    /** Behind the PC's name. */
    val chip: Color?,
    val theme: TetherColors,
) {
    val accent get() = theme.accent
}

fun padInk(colors: TetherColors, behind: Boolean): PadInk = if (behind) {
    // Over a picture of any brightness: the same in every theme.
    val dark = DarkColors
    val glass = dark.window.copy(alpha = 0.76f)
    val rim = dark.text.copy(alpha = 0.42f)
    PadInk(
        button = glass, small = glass, line = rim, plate = dark.window.copy(alpha = 0.38f),
        base = dark.window.copy(alpha = 0.45f), baseLine = dark.text.copy(alpha = 0.55f),
        liveBase = dark.selected.copy(alpha = 0.6f), text = dark.text, quiet = dark.text,
        dip = dark.muted.copy(alpha = 0.45f), dots = null, chip = glass, theme = dark,
    )
} else {
    PadInk(
        button = colors.raise, small = colors.card, line = colors.line, plate = colors.card,
        base = colors.card, baseLine = colors.line, liveBase = colors.selected, text = colors.text,
        quiet = colors.muted, dip = colors.muted.copy(alpha = 0.45f), dots = colors.line, chip = null, theme = colors,
    )
}

/** The words on the buttons, measured once. Larger text makes them larger as far as the buttons have room. */
class PadWords(
    val lt: TextLayoutResult, val lb: TextLayoutResult, val rb: TextLayoutResult, val rt: TextLayoutResult,
    val back: TextLayoutResult, val start: TextLayoutResult,
    val a: TextLayoutResult, val b: TextLayoutResult, val x: TextLayoutResult, val y: TextLayoutResult,
)

@Composable
fun rememberPadWords(scale: Float): PadWords {
    val measurer = rememberTextMeasurer(10)
    val density = LocalDensity.current
    return remember(measurer, density, scale) {
        val own = Density(density.density * scale, minOf(density.fontScale, MOST_TEXT))
        fun word(text: String, size: Float) =
            measurer.measure(text, inter(size, 700), softWrap = false, maxLines = 1, density = own)
        PadWords(
            word("LT", 18f), word("LB", 18f), word("RB", 18f), word("RT", 18f),
            word("Back", 13.5f), word("Start", 13.5f),
            word("A", 27f), word("B", 27f), word("X", 27f), word("Y", 27f),
        )
    }
}

/** The shapes that take some working out, made once for a layout. */
class PadShapes(layout: GamepadLayout) {
    val cross = cross(layout.dpadX, layout.dpadY)
    /** Up, right, down, left. */
    val arrows = Array(4) { arrow(layout.dpadX, layout.dpadY, it) }
    val leftTrigger = button(layout.ltX)
    val rightTrigger = button(layout.rtX)
    /** The dots, from the clearest to the faintest. */
    val dots = dots(layout)

    private fun button(x: Float) = Path().apply {
        addRoundRect(androidx.compose.ui.geometry.RoundRect(Rect(Offset(x, GamepadLayout.ROW), 50f, 28f), CornerRadius(16f)))
    }

    private fun Rect(middle: Offset, w: Float, h: Float) =
        Rect(middle.x - w, middle.y - h, middle.x + w, middle.y + h)

    private fun arrow(x: Float, y: Float, turn: Int): Path {
        val (dx, dy) = WAYS[turn]
        // Along the way it points, and across.
        fun at(along: Float, across: Float) = Offset(x + dx * along - dy * across, y + dy * along + dx * across)
        return Path().apply {
            at(ARROW - 3.5f, -6f).let { moveTo(it.x, it.y) }
            at(ARROW + 3.5f, 0f).let { lineTo(it.x, it.y) }
            at(ARROW - 3.5f, 6f).let { lineTo(it.x, it.y) }
        }
    }

    private fun cross(x: Float, y: Float): Path {
        val c = HALF
        val r = 9f
        val s = ARM - c - r
        val w = 2 * c - 2 * r
        return Path().apply {
            moveTo(x - c, y - ARM + r)
            relativeQuadraticTo(0f, -r, r, -r); relativeLineTo(w, 0f); relativeQuadraticTo(r, 0f, r, r)
            relativeLineTo(0f, s); relativeLineTo(s, 0f)
            relativeQuadraticTo(r, 0f, r, r); relativeLineTo(0f, w); relativeQuadraticTo(0f, r, -r, r)
            relativeLineTo(-s, 0f); relativeLineTo(0f, s)
            relativeQuadraticTo(0f, r, -r, r); relativeLineTo(-w, 0f); relativeQuadraticTo(-r, 0f, -r, -r)
            relativeLineTo(0f, -s); relativeLineTo(-s, 0f)
            relativeQuadraticTo(-r, 0f, -r, -r); relativeLineTo(0f, -w); relativeQuadraticTo(0f, -r, r, -r)
            relativeLineTo(s, 0f)
            close()
        }
    }

    private fun dots(l: GamepadLayout): List<List<Offset>> {
        val steps = List(DOT_STEPS) { mutableListOf<Offset>() }
        var x = 11f
        while (x < l.width - 30f) {
            var y = 11f
            while (y < l.height - 24f) {
                val near = minOf(
                    hypot(x - l.leftStickX - 4f, y - l.leftStickY - 34f), hypot(x - l.rightStickX, y - l.rightStickY + 26f),
                )
                val clear = ((150f - near) / 60f).coerceAtMost(1f)
                if (x > 30f && y > 96f && clear > 0f) {
                    steps[((1f - clear) * DOT_STEPS).toInt().coerceAtMost(DOT_STEPS - 1)] += Offset(x, y)
                }
                y += 22f
            }
            x += 22f
        }
        return steps
    }
}

/** In the units of the [layout], as all that follows. */
fun DrawScope.inUnits(layout: GamepadLayout, draw: DrawScope.() -> Unit) {
    val dp = density
    withTransform({
        translate(layout.left * dp, layout.top * dp)
        scale(layout.scale * dp, layout.scale * dp, Offset.Zero)
    }, draw)
}

/** The fine dots where the thumbs work. They never change. */
fun DrawScope.dots(shapes: PadShapes, ink: PadInk) {
    val color = ink.dots ?: return
    shapes.dots.forEachIndexed { step, points ->
        val clear = 1f - (step + 0.5f) / DOT_STEPS
        drawPoints(points, PointMode.Points, color, 2.6f, StrokeCap.Round, alpha = if (step == 0) 1f else clear)
    }
}

/** Every button as it is now. */
fun DrawScope.pad(touch: PadTouch, shapes: PadShapes, words: PadWords, ink: PadInk) {
    val l = touch.layout
    val keys = touch.keys
    val buttons = keys ushr 16
    trigger(shapes.leftTrigger, l.ltX, l.leftRailX, keys shr 8 and 0xFF, touch.touches(PadPart.LT), words.lt, ink)
    trigger(shapes.rightTrigger, l.rtX, l.rightRailX, keys and 0xFF, touch.touches(PadPart.RT), words.rt, ink)
    box(l.lbX, 100f, 56f, 16f, buttons and PadButton.LB != 0, ink.button, words.lb, ink)
    box(l.rbX, 100f, 56f, 16f, buttons and PadButton.RB != 0, ink.button, words.rb, ink)
    box(l.backX, 60f, 44f, 14f, buttons and PadButton.BACK != 0, ink.small, words.back, ink)
    box(l.startX, 60f, 44f, 14f, buttons and PadButton.START != 0, ink.small, words.start, ink)
    val guide = Offset(l.middle, GamepadLayout.ROW)
    val guided = buttons and PadButton.GUIDE != 0
    round(guide, 24f, guided, ink.small, ink)
    drawCircle(if (guided) ink.theme.onAccent else ink.text, 8.5f, guide, style = Stroke(2.5f))
    dpad(l, buttons, shapes, ink)
    faces(l, buttons, words, ink)
    stick(touch, 0, l.size.stickBase / 2, buttons and PadButton.L3 != 0, ink)
    stick(touch, 1, l.size.stickBase / 2, buttons and PadButton.R3 != 0, ink)
}

private fun DrawScope.box(
    x: Float, wide: Float, high: Float, corner: Float, down: Boolean, fill: Color, word: TextLayoutResult, ink: PadInk,
) {
    val from = Offset(x - wide / 2, GamepadLayout.ROW - high / 2)
    val size = Size(wide, high)
    drawRoundRect(if (down) ink.accent else fill, from, size, CornerRadius(corner))
    drawRoundRect(if (down) ink.accent else ink.line, from, size, CornerRadius(corner), style = Stroke(1.5f))
    word(word, x, GamepadLayout.ROW, if (down) ink.theme.onAccent else ink.text)
}

private fun DrawScope.round(at: Offset, radius: Float, down: Boolean, fill: Color, ink: PadInk) {
    drawCircle(if (down) ink.accent else fill, radius, at)
    drawCircle(if (down) ink.accent else ink.line, radius, at, style = Stroke(1.5f))
}

/** With its middle at [x] and that of its capitals at [y]. */
private fun DrawScope.word(word: TextLayoutResult, x: Float, y: Float, color: Color) {
    // It was measured in the pixels of the screen, so that it is as sharp as any other text.
    val pixel = 1f / word.layoutInput.density.density
    val capitals = with(word.layoutInput.density) { word.layoutInput.style.fontSize.toPx() } * 0.36f
    scale(pixel, pixel, Offset(x, y)) {
        drawText(word, color, Offset(x - word.size.width / 2f, y + capitals - word.firstBaseline))
    }
}

private fun DrawScope.trigger(
    shape: Path, x: Float, rail: Float, value: Int, held: Boolean, word: TextLayoutResult, ink: PadInk,
) {
    val part = value / 255f
    val top = GamepadLayout.ROW - 28f
    drawPath(shape, ink.button)
    if (value > 0) {
        clipRect(x - 50f, top, x + 50f, top + 56f * part) { drawPath(shape, ink.accent, alpha = 0.5f) }
    }
    drawPath(shape, if (held || value > 0) ink.accent else ink.line, style = Stroke(1.5f))
    word(word, x, GamepadLayout.ROW, ink.text)
    val from = Offset(rail - 4f, top + 4f)
    drawRoundRect(ink.button, from, Size(8f, 48f), CornerRadius(4f))
    drawRoundRect(ink.line, from, Size(8f, 48f), CornerRadius(4f), style = Stroke(1f))
    if (value > 0) drawRoundRect(ink.accent, from, Size(8f, 48f * part), CornerRadius(minOf(4f, 24f * part)))
}

private fun DrawScope.dpad(l: GamepadLayout, buttons: Int, shapes: PadShapes, ink: PadInk) {
    val middle = Offset(l.dpadX, l.dpadY)
    drawCircle(ink.plate, 72f, middle)
    var dx = 0f
    var dy = 0f
    for (way in 0..3) {
        if (buttons and DPAD[way] == 0) continue
        dx += WAYS[way].x
        dy += WAYS[way].y
    }
    val pressed = dx != 0f || dy != 0f
    val angle = if (pressed) atan2(dy, dx) * DEGREES else 0f
    if (pressed) {
        drawCircle(ink.accent, 72f, middle, style = Stroke(2.5f))
        quarter(middle, 72f, angle, ink)
    }
    drawPath(shapes.cross, ink.button)
    if (pressed) {
        clipPath(shapes.cross) {
            for (way in 0..3) {
                if (buttons and DPAD[way] == 0) continue
                val to = middle + WAYS[way] * ARM
                val side = Offset(WAYS[way].y, WAYS[way].x) * HALF
                val near = middle + WAYS[way] * HALF
                val from = Offset(minOf(near.x - side.x, near.x + side.x, to.x), minOf(near.y - side.y, near.y + side.y, to.y))
                val end = Offset(maxOf(near.x - side.x, near.x + side.x, to.x), maxOf(near.y - side.y, near.y + side.y, to.y))
                drawRect(ink.accent, from, Size(end.x - from.x, end.y - from.y))
            }
        }
    }
    drawPath(shapes.cross, ink.line, style = Stroke(1.5f))
    for (way in 0..3) {
        val down = buttons and DPAD[way] != 0
        drawPath(
            shapes.arrows[way], if (down) ink.theme.onAccent else ink.text,
            style = Stroke(2.2f, cap = StrokeCap.Round, join = StrokeJoin.Round),
        )
    }
    if (pressed) bow(middle, 70f, angle, 43f, ink)
}

private fun DrawScope.faces(l: GamepadLayout, buttons: Int, words: PadWords, ink: PadInk) {
    val middle = Offset(l.faceX, l.faceY)
    val plate = l.size.plate / 2
    drawCircle(ink.plate, plate, middle)
    if (buttons and FACES != 0) drawCircle(ink.accent, plate, middle, style = Stroke(2.5f))
    for (each in 0..3) if (buttons and FACE[each] != 0) quarter(middle, plate, each * 90f - 90f, ink)
    for (each in 0..3) if (buttons and FACE[each] != 0) bow(middle, plate - 2f, each * 90f - 90f, 43f, ink)
    for (each in 0..3) {
        val down = buttons and FACE[each] != 0
        val at = middle + WAYS[each] * l.size.faceOff
        round(at, l.size.face / 2, down, ink.button, ink)
        val (word, color) = when (each) {
            0 -> words.y to ink.theme.warn
            1 -> words.b to ink.theme.danger
            2 -> words.a to ink.theme.ok
            else -> words.x to ink.theme.icon
        }
        word(word, at.x, at.y, if (down) ink.theme.onAccent else color)
    }
}

/** The quarter of a plate that a thumb is on: it shows beside the thumb. */
private fun DrawScope.quarter(middle: Offset, radius: Float, angle: Float, ink: PadInk) = drawArc(
    ink.accent, angle - 45f, 90f, true, Offset(middle.x - radius, middle.y - radius), Size(radius * 2, radius * 2), 0.34f,
)

private fun DrawScope.bow(middle: Offset, radius: Float, angle: Float, half: Float, ink: PadInk) = drawArc(
    ink.accent, angle - half, half * 2, false, Offset(middle.x - radius, middle.y - radius), Size(radius * 2, radius * 2),
    style = Stroke(7f, cap = StrokeCap.Round),
)

private fun DrawScope.stick(touch: PadTouch, side: Int, base: Float, clicked: Boolean, ink: PadInk) {
    val held = touch.stickHeld(side)
    val at = Offset(touch.stickX(side), touch.stickY(side))
    val x = touch.pushX(side)
    val y = touch.pushY(side)
    drawCircle(if (held || clicked) ink.liveBase else ink.base, base, at)
    drawCircle(
        if (held || clicked) ink.accent else ink.baseLine, base, at,
        style = Stroke(if (clicked) 7f else if (held) 2.5f else 2f),
    )
    val knob = Offset(at.x + x * PadTouch.FULL_PUSH, at.y + y * PadTouch.FULL_PUSH)
    drawCircle(if (held) ink.accent else ink.button, 32f, knob)
    if (!held) drawCircle(ink.line, 32f, knob, style = Stroke(1.5f))
    drawCircle(ink.dip, 23f, knob, style = Stroke(1.5f))
    val push = hypot(x, y)
    if (held && push > 0.04f) bow(at, 96f, atan2(y, x) * DEGREES, 22f * push, ink)
}

/** The ring round the cross, as far as it has come. */
fun DrawScope.leaveRing(part: Float, ink: PadInk) {
    val radius = LEAVE_RING * density
    val from = Offset(center.x - radius, center.y - radius)
    val size = Size(radius * 2, radius * 2)
    drawArc(ink.line, 0f, 360f, false, from, size, style = Stroke(4f * density))
    drawArc(ink.accent, -90f, 360f * part, false, from, size, style = Stroke(4f * density, cap = StrokeCap.Round))
}

/** How far the words on the buttons grow with the phone's text. */
internal const val MOST_TEXT = 1.3f
private const val LEAVE_RING = 31f
private const val DOT_STEPS = 6
private const val DEGREES = 57.29578f

/** The D-pad: how long an arm is, half of how wide, and how far out its arrow is. */
private const val ARM = 66f
private const val HALF = 23f
private const val ARROW = 46f

/** Up, right, down and left, and what is there on the D-pad and on the plate of A, B, X and Y. */
private val WAYS = arrayOf(Offset(0f, -1f), Offset(1f, 0f), Offset(0f, 1f), Offset(-1f, 0f))
private val DPAD = intArrayOf(PadButton.UP, PadButton.RIGHT, PadButton.DOWN, PadButton.LEFT)
private val FACE = intArrayOf(PadButton.Y, PadButton.B, PadButton.A, PadButton.X)
private const val FACES = PadButton.A or PadButton.B or PadButton.X or PadButton.Y
