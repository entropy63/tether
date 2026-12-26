package app.tether.phone.input

import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.sqrt

/**
 * Turns how the phone is turned into how far the pointer goes, in the PC's pixels.
 *
 * Everything is taken around the direction of gravity: turning is around the upright line,
 * tilting around the level line across where the phone points. So it does not matter how the
 * phone is rolled in the hand. Axes are the screen's: x to its right, y to its top, z out of it.
 */
class AirPointer(
    /** 1 is the usual way. */
    private val speed: () -> Float,
) {
    private val pixels = Pixels()
    private var last: Long? = null
    private var sentAt = 0L
    /** The part of the turning that is evened out. */
    private var calmX = 0f
    private var calmY = 0f
    /** What it has been lately, without the trembling: what tells a slow turn from a phone at rest. */
    private var steadyX = 0f
    private var steadyY = 0f
    /**
     * The level lines to the right of where the phone's top points and of where its back does, the
     * last time. Each stays on its own side: right stays right, wherever the phone is tilted.
     */
    private var byTop: FloatArray? = null
    private var byBack: FloatArray? = null

    /**
     * [rates] in radians a second, as the gyroscope gives them; [gravity] as Android gives it,
     * away from the ground and of any length; [nanos] when that was.
     */
    fun move(rates: FloatArray, gravity: FloatArray, nanos: Long): InputEvent.Move? {
        val up = up(gravity)
        if (up == null || !length(rates).isFinite()) return null
        val before = last
        last = nanos
        // The first one, one told twice, or a clock that went back.
        if (before == null || nanos <= before) {
            if (before == null || sentAt > nanos) sentAt = nanos
            return null
        }
        // A reading says nothing about a gap before it.
        val millis = ((nanos - before) / 1e6f).coerceAtMost(LONGEST)
        val turned = -dot(rates, up)
        val tilted = -dot(rates, across(up))

        // A trembling hand is quicker than it is far: slow turning is evened out over a moment,
        // quick turning goes on at once. Together they are always the whole turn.
        val direct = part(hypot(turned, tilted), CALM_BELOW, DIRECT_ABOVE)
        val follow = millis / (CALM_MS + millis)
        calmX += (turned * (1 - direct) - calmX) * follow
        calmY += (tilted * (1 - direct) - calmY) * follow
        val x = turned * direct + calmX
        val y = tilted * direct + calmY

        val fast = hypot(x, y)
        // A quick turn is not to hold the rest open long after it.
        val counts = minOf(1f, FREE_ABOVE / hypot(turned, tilted).coerceAtLeast(FREE_ABOVE))
        val settle = millis / (STEADY_MS + millis)
        steadyX += (turned * counts - steadyX) * settle
        steadyY += (tilted * counts - steadyY) * settle
        val sure = maxOf(hypot(steadyX, steadyY), fast - TREMBLE)
        // Out of the rest it comes little by little, so that nothing jumps.
        val far = part(sure, REST_BELOW, FREE_ABOVE) * gain(fast) * PIXELS * speed() * millis / 1_000
        pixels.add(x * far, y * far, millis)
        if (nanos - sentAt < BETWEEN_NANOS) return null
        sentAt = nanos
        return pixels.take()
    }

    /** Starting anew, however the phone is held by now. */
    fun reset() {
        rest()
        byTop = null
        byBack = null
    }

    /** Nothing of this moves the pointer. Which side is right is still followed. */
    fun skip(gravity: FloatArray) {
        rest()
        up(gravity)?.let(::across)
    }

    private fun rest() {
        last = null
        sentAt = 0
        calmX = 0f
        calmY = 0f
        steadyX = 0f
        steadyY = 0f
        pixels.reset()
    }

    /** Of length 1; `null` when the reading says nothing. */
    private fun up(gravity: FloatArray): FloatArray? =
        length(gravity).let { long -> if (!long.isFinite() || long < LEAST_GRAVITY) null else unit(gravity) }

    /**
     * The level line to the right of where the phone points. That is its top; held upright, where
     * the top points at the ceiling, it is its back. In between it goes over from one to the other.
     */
    private fun across(up: FloatArray): FloatArray {
        // top x up, and up x screen. The first is as long as the top is level.
        val top = floatArrayOf(up[2], 0f, -up[0])
        val back = unit(floatArrayOf(up[1], -up[0], 0f))
        // Only at the ceiling: at the floor it is the top that points, as with an arm that hangs down.
        val upright = part(up[1], TOP_BELOW, BACK_ABOVE)
        var known = byTop
        if (known == null) {
            // Its top a little past the ceiling and the screen facing down: over someone who lies.
            val over = upright > 0 && dot(unit(top), back) < -0.5f
            known = when {
                upright > 0.5f || over -> back
                length(top) > STRAIGHT_DOWN -> unit(top)
                // It points nowhere yet.
                else -> return FloatArray(3)
            }
            if (upright > 0.5f || over) byBack = back
        }
        // Tilted on past the ceiling, the top points the other way, but right stays right.
        val line = if (length(top) < STRAIGHT) known else beside(unit(top), known)
        byTop = line
        if (upright == 0f) {
            byBack = null
            return line
        }
        val behind = beside(back, byBack ?: line)
        byBack = behind
        return unit(FloatArray(3) { line[it] * (1 - upright) + behind[it] * upright })
    }

    /** [line], or the other way along it, so that it is on the side of [known]. */
    private fun beside(line: FloatArray, known: FloatArray): FloatArray =
        if (dot(line, known) < 0) FloatArray(3) { -line[it] } else line

    companion object {
        // What to change when it does not feel right in the hand. Turning is in radians a second (1 is 57 degrees).

        /** How far a turn goes at the usual pace: about 1920 pixels for 30 degrees. */
        const val PIXELS = 3_600f
        /** Slower than this is a phone at rest. Higher: calmer, but small moves get lost. */
        const val REST_BELOW = 0.02f
        /** From here on nothing is held back any more. */
        const val FREE_ABOVE = 0.07f
        /** How much of a turn may be the trembling of the hand, and over how long that is told from a slow turn. */
        const val TREMBLE = 0.015f
        const val STEADY_MS = 400f
        /** Turning is evened out below this, and not at all above the other. */
        const val CALM_BELOW = 0.08f
        const val DIRECT_ABOVE = 0.35f
        /** Over how long. Higher: calmer, but the pointer comes later. */
        const val CALM_MS = 100f
        /** How much less a slow turn goes, and how much more a quick one. */
        const val SLOW = 0.6f
        const val FAST = 1.8f
        private const val SLOW_BELOW = 0.1f
        /** 30 degrees in a second. */
        private const val USUAL = 0.5236f
        private const val FAST_ABOVE = 3f

        /** How high the top points, as a sine, for it to be still the top (50 degrees) or only the back (75). */
        private const val TOP_BELOW = 0.766f
        private const val BACK_ABOVE = 0.966f

        /** A top this level or less points up or down, and no longer anywhere else; and the least to start from. */
        private const val STRAIGHT = 0.1f
        private const val STRAIGHT_DOWN = 0.02f

        /** Milliseconds one reading stands for at most. */
        const val LONGEST = 40f
        /** A finger's moves come up to 120 times a second; these come no oftener. */
        private const val BETWEEN_NANOS = 7_900_000L
        private const val LEAST_GRAVITY = 0.01f

        /** A slow turn is exact, a quick one goes far. */
        fun gain(fast: Float): Float =
            if (fast < USUAL) SLOW + (1 - SLOW) * part(fast, SLOW_BELOW, USUAL)
            else 1 + (FAST - 1) * part(fast, USUAL, FAST_ABOVE)

        /** Where [value] is on the way from [from] to [to], 0 to 1. */
        private fun part(value: Float, from: Float, to: Float) = ((value - from) / (to - from)).coerceIn(0f, 1f)

        private fun dot(a: FloatArray, b: FloatArray) = a[0] * b[0] + a[1] * b[1] + a[2] * b[2]

        private fun length(a: FloatArray) = sqrt(dot(a, a))

        /** Of length 1, or nothing where there is no direction. */
        private fun unit(a: FloatArray): FloatArray =
            length(a).let { long -> if (long < 1e-4f) FloatArray(3) else FloatArray(3) { a[it] / long } }
    }
}
