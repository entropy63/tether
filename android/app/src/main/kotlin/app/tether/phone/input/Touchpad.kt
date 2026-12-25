package app.tether.phone.input

import kotlin.math.hypot

/** Turns how far a finger went, in dp, into how far the pointer goes, in the PC's pixels. */
class PointerSpeed {
    private var restX = 0f
    private var restY = 0f

    fun move(dx: Float, dy: Float, millis: Long): InputEvent.Move? {
        val gain = gain(hypot(dx, dy) / millis.coerceAtLeast(1))
        // What is less than a pixel is kept for the next time, so slow moves get there.
        restX += dx * gain
        restY += dy * gain
        val x = restX.toInt()
        val y = restY.toInt()
        restX -= x
        restY -= y
        return if (x == 0 && y == 0) null else InputEvent.Move(x, y)
    }

    fun reset() {
        restX = 0f
        restY = 0f
    }

    companion object {
        const val SLOW = 1.2f
        const val FAST = 4f
        private const val SLOW_BELOW = 0.15f
        private const val FAST_ABOVE = 1.5f

        /** A slow finger is exact, a fast one goes far. Speed in dp a millisecond. */
        fun gain(speed: Float): Float =
            SLOW + (FAST - SLOW) * ((speed - SLOW_BELOW) / (FAST_ABOVE - SLOW_BELOW)).coerceIn(0f, 1f)
    }
}

/** Wheel travel from how far a finger went, in dp. Content follows the finger, as on the phone. */
class Wheel {
    private var rest = 0f

    fun drag(dy: Float): InputEvent.Scroll? {
        rest += dy * PER_DP
        val units = rest.toInt()
        rest -= units
        return if (units == 0) null else InputEvent.Scroll(units)
    }

    fun reset() {
        rest = 0f
    }

    companion object {
        /** A notch (120) for every 30 dp. */
        const val PER_DP = 4f
        const val NOTCH = 120
    }
}

/**
 * What the fingers on the pad mean. Positions are in dp, times in milliseconds.
 *
 * One finger moves the pointer and a tap clicks. Tap, then put the finger down again
 * and move: that drags. Two fingers tap for a right click and drag to scroll.
 */
class Touchpad(
    private val out: (InputEvent) -> Unit,
    /** Run something after a time; what it returns calls it off. */
    private val later: (Long, () -> Unit) -> (() -> Unit),
    private val dragStarted: () -> Unit = {},
) {
    private class Finger(val startX: Float, val startY: Float, var x: Float, var y: Float, var at: Long) {
        fun travelled() = hypot(x - startX, y - startY)
    }

    private enum class Mode { Idle, One, Move, Drag, Two, Scroll, Ignore }

    private val fingers = LinkedHashMap<Long, Finger>()
    private var mode = Mode.Idle
    private var primary = 0L
    private var downAt = 0L
    /** A tap whose click has not been sent: it may turn out to be the start of a drag. */
    private var waiting: (() -> Unit)? = null
    /** This touch came right after a tap. */
    private var afterTap = false
    private val speed = PointerSpeed()
    private val wheel = Wheel()

    fun down(id: Long, x: Float, y: Float, at: Long) {
        fingers[id] = Finger(x, y, x, y, at)
        when {
            fingers.size == 1 -> {
                primary = id
                downAt = at
                mode = Mode.One
                speed.reset()
                wheel.reset()
                afterTap = waiting != null
                waiting?.invoke()
                waiting = null
            }
            fingers.size == 2 && mode == Mode.One -> {
                tapWasAClick()
                mode = Mode.Two
            }
            // A third finger, or one more while already busy with something else.
            fingers.size > 2 && (mode == Mode.Two || mode == Mode.Scroll) -> mode = Mode.Ignore
        }
    }

    fun move(id: Long, x: Float, y: Float, at: Long) {
        val finger = fingers[id] ?: return
        val dx = x - finger.x
        val dy = y - finger.y
        val millis = at - finger.at
        finger.x = x
        finger.y = y
        finger.at = at
        when (mode) {
            Mode.One -> {
                val far = finger.travelled()
                // A finger that has rested is not tapping, so even a small move counts.
                val rested = !afterTap && at - downAt > TAP_MS && far > 1f
                if (far <= SLOP && !rested) return
                mode = if (afterTap) Mode.Drag else Mode.Move
                if (mode == Mode.Drag) {
                    afterTap = false
                    out(InputEvent.Button(MouseButton.Left, true))
                    dragStarted()
                }
                // All of the way from where it came down: nothing is lost to the slop.
                speed.move(x - finger.startX, y - finger.startY, at - downAt)?.let(out)
            }
            Mode.Move, Mode.Drag -> if (id == primary) speed.move(dx, dy, millis)?.let(out)
            Mode.Two -> if (finger.travelled() > SLOP) {
                mode = Mode.Scroll
                wheel.drag((y - finger.startY) / 2)?.let(out)
            }
            // Each of the two fingers moves it by half: together, by what they moved.
            Mode.Scroll -> wheel.drag(dy / 2)?.let(out)
            Mode.Idle, Mode.Ignore -> Unit
        }
    }

    fun up(id: Long, at: Long) {
        if (fingers.remove(id) == null) return
        when (mode) {
            Mode.One -> {
                val tap = at - downAt <= TAP_MS
                if (afterTap) {
                    tapWasAClick()
                    // A second tap: a double click.
                    if (tap) out(InputEvent.Click(MouseButton.Left))
                } else if (tap) {
                    waiting = later(DRAG_WINDOW_MS) {
                        waiting = null
                        out(InputEvent.Click(MouseButton.Left))
                    }
                }
                mode = Mode.Ignore
            }
            Mode.Drag -> if (id == primary) {
                out(InputEvent.Button(MouseButton.Left, false))
                mode = Mode.Ignore
            }
            Mode.Move -> if (id == primary) mode = Mode.Ignore
            Mode.Two -> if (fingers.isEmpty() && at - downAt <= TWO_TAP_MS) {
                out(InputEvent.Click(MouseButton.Right))
            }
            Mode.Scroll, Mode.Idle, Mode.Ignore -> Unit
        }
        if (fingers.isEmpty()) mode = Mode.Idle
    }

    /** The screen took the fingers away: let go, and click nothing more. */
    fun cancel() {
        if (mode == Mode.Drag) out(InputEvent.Button(MouseButton.Left, false))
        waiting?.invoke()
        waiting = null
        afterTap = false
        fingers.clear()
        mode = Mode.Idle
    }

    private fun tapWasAClick() {
        if (!afterTap) return
        afterTap = false
        out(InputEvent.Click(MouseButton.Left))
    }

    companion object {
        /** A finger that moves less than this has not moved. */
        const val SLOP = 6f
        const val TAP_MS = 220L
        const val TWO_TAP_MS = 300L
        /** How long after a tap a second touch still turns it into a drag. */
        const val DRAG_WINDOW_MS = 170L
    }
}
