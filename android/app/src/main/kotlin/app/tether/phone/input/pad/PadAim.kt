package app.tether.phone.input.pad

import kotlin.math.hypot
import kotlin.math.sqrt

/**
 * Turns how quickly the phone is turned into a push of the right stick. Turning is taken around
 * the upright line, tilting around the level line along the phone's long side, as it lies in two
 * hands: so it does not matter how steeply it is held. Axes are the screen's, as for the air
 * mouse: x to its right, y to its top, z out of it.
 */
class PadAim {
    /** -1 to 1, to the right and down, as a thumb pushes the stick. */
    var x = 0f
        private set
    var y = 0f
        private set

    /** [rates] in radians a second; [gravity] away from the ground, of any length; [feel] as that of the stick. */
    fun turned(rates: FloatArray, gravity: FloatArray, feel: Float) {
        val long = sqrt(gravity[0] * gravity[0] + gravity[1] * gravity[1] + gravity[2] * gravity[2])
        if (!long.isFinite() || long < LEAST_GRAVITY) return rest()
        val ux = gravity[0] / long
        val uy = gravity[1] / long
        val uz = gravity[2] / long
        val right = -(rates[0] * ux + rates[1] * uy + rates[2] * uz)
        // What is level of the line to the screen's right.
        val level = sqrt((1 - ux * ux).coerceAtLeast(0f))
        val up = if (level < LEAST_LEVEL) 0f
        else (rates[0] * (1 - ux * ux) - rates[1] * ux * uy - rates[2] * ux * uz) / level
        val fast = hypot(right, up) * DEGREES
        val push = push(fast, feel)
        if (push <= 0f || !push.isFinite()) return rest()
        x = right * DEGREES / fast * push
        y = -up * DEGREES / fast * push
    }

    fun rest() {
        x = 0f
        y = 0f
    }

    companion object {
        // What to change when it does not feel right in the hand. Turning is in degrees a second.

        /** Slower than this is a hand that holds still. */
        const val REST_BELOW = 1.5f
        /** Here it is a full push, at a feel of 100 %. */
        const val FULL_AT = 120f
        /** Where it begins: less a game takes for a stick at rest. */
        const val LEAST_PUSH = 0.24f
        /** Microseconds from one reading to the next: about as often as the PC is told. */
        const val READ_EVERY = 8_000

        private const val DEGREES = 57.29578f
        private const val LEAST_GRAVITY = 0.01f
        private const val LEAST_LEVEL = 0.2f

        fun push(fast: Float, feel: Float): Float {
            if (fast < REST_BELOW) return 0f
            return (LEAST_PUSH + (1 - LEAST_PUSH) * (fast - REST_BELOW) / (FULL_AT - REST_BELOW) * feel).coerceAtMost(1f)
        }
    }
}
