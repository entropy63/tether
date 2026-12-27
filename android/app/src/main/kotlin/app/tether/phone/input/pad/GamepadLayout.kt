package app.tether.phone.input.pad

import kotlin.math.hypot

/** How large A, B, X and Y are; what is next to them makes room. All in the units of [GamepadLayout]. */
enum class ButtonSize(
    val id: String,
    /** How wide A, B, X and Y are drawn, and how far each is from the middle of the four. */
    val face: Float,
    val faceOff: Float,
    /** The plate under them. */
    val plate: Float,
    val stickBase: Float,
) {
    Small("small", 60f, 52f, 176f, 120f),
    Medium("medium", 64f, 56f, 188f, 120f),
    Large("large", 72f, 60f, 204f, 132f),
}

/** What a finger can land on. */
enum class PadPart { LT, RT, LB, RB, Back, Start, Guide, LeftStick, RightStick, Dpad, Face, Leave, Settings }

/**
 * Where everything of the gamepad is. The numbers are those of the drawing, a page of 824 x 384:
 * what is at a side keeps its distance to that side, the upper row to the top, the rest to the
 * bottom, and the middle stays in the middle. A smaller page shows all of it smaller, so that
 * nothing ever lies on something else; [scale] says by how much, and [x] and [y] turn a place on
 * the page in dp into one here.
 */
class GamepadLayout private constructor(
    val width: Float,
    val height: Float,
    val size: ButtonSize,
    /** How many dp one unit is. */
    val scale: Float,
    /** Where on the page the units begin, in dp. */
    val left: Float,
    val top: Float,
) {
    fun x(dp: Float) = (dp - left) / scale
    fun y(dp: Float) = (dp - top) / scale

    val middle = width / 2

    private fun low(y: Float) = height - (HEIGHT - y)

    val ltX = 90f
    val lbX = 216f
    val leftRailX = 148f
    val rtX = width - ltX
    val rbX = width - lbX
    val rightRailX = width - leftRailX
    val backX = middle - 78f
    val startX = middle + 78f

    val leftStickX = 134f
    val leftStickY = low(190f)
    val rightStickX = width - if (size == ButtonSize.Large) 276f else 264f
    val rightStickY = low(if (size == ButtonSize.Large) 290f else 284f)
    val dpadX = 264f
    val dpadY = low(284f)
    val faceX = width - 134f
    val faceY = low(if (size == ButtonSize.Large) 188f else 190f)
    val leaveX = middle - 28f
    val settingsX = middle + 28f
    val smallY = low(332f)
    val nameY = low(286f)

    /** What is under a finger that lands here; `null` where nothing is. */
    fun at(x: Float, y: Float): PadPart? {
        if (y in ROW_TOP..ROW_BOTTOM) {
            return when {
                near(x, ltX, 54f) -> PadPart.LT
                near(x, lbX, 54f) -> PadPart.LB
                near(x, backX, 34f) -> PadPart.Back
                near(x, middle, 32f) -> PadPart.Guide
                near(x, startX, 34f) -> PadPart.Start
                near(x, rbX, 54f) -> PadPart.RB
                near(x, rtX, 54f) -> PadPart.RT
                else -> null
            }
        }
        // Not nearer to the edges: from there Android's own swipes come.
        if (y < STICKS_TOP || y > height - EDGE || x < EDGE || x > width - EDGE) return null
        return when {
            hypot(x - faceX, y - faceY) <= size.plate / 2 -> PadPart.Face
            hypot(x - dpadX, y - dpadY) <= DPAD_TOUCH -> PadPart.Dpad
            near(y, smallY, 28f) && near(x, leaveX, 28f) -> PadPart.Leave
            near(y, smallY, 28f) && near(x, settingsX, 28f) -> PadPart.Settings
            x < middle -> PadPart.LeftStick
            else -> PadPart.RightStick
        }
    }

    private fun near(a: Float, b: Float, within: Float) = a >= b - within && a < b + within

    companion object {
        /** The page of the drawing. */
        const val WIDTH = 824f
        const val HEIGHT = 384f

        /** The middle of the upper row, and from where to where it is touched: above, a swipe is Android's. */
        const val ROW = 52f
        const val ROW_TOP = 28f
        const val ROW_BOTTOM = 84f
        const val STICKS_TOP = 96f
        /** How far from the sides and the bottom nothing is touched. */
        const val EDGE = 32f

        const val DPAD_TOUCH = 76f
        /** A finger this near to the middle of the D-pad presses nothing. */
        const val DPAD_DEAD = 12f

        /** What the drawing keeps free anyway: at the sides room for a camera, above and below for a rim. */
        private const val FREE_SIDE = 32f
        private const val FREE_END = 24f

        /** For a page of that many dp, of which the last four are taken by a camera or by Android. */
        fun of(
            width: Float, height: Float, size: ButtonSize,
            left: Float = 0f, top: Float = 0f, right: Float = 0f, bottom: Float = 0f,
        ): GamepadLayout {
            // As much smaller as it takes for the page and what is taken of it to be beside each other.
            fun fits(room: Float, whole: Float, before: Float, after: Float, free: Float) = minOf(
                minOf(room / whole, (room - before - after) / (whole - 2 * free)),
                (room - maxOf(before, after)) / (whole - free),
            )
            val scale = minOf(fits(width, WIDTH, left, right, FREE_SIDE), fits(height, HEIGHT, top, bottom, FREE_END))
                .coerceIn(0.01f, 1f)
            val side = FREE_SIDE * scale
            val end = FREE_END * scale
            val fromLeft = (left - side).coerceAtLeast(0f)
            val fromTop = (top - end).coerceAtLeast(0f)
            val wide = width - fromLeft - (right - side).coerceAtLeast(0f)
            val high = height - fromTop - (bottom - end).coerceAtLeast(0f)
            return GamepadLayout(wide / scale, high / scale, size, scale, fromLeft, fromTop)
        }
    }
}
