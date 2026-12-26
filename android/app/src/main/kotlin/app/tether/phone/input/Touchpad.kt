package app.tether.phone.input

import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.roundToInt

/** Whole pixels out of parts of them. What is less than one waits, and the time it took waits with it. */
internal class Pixels {
    private var restX = 0f
    private var restY = 0f
    private var restMillis = 0f

    fun add(x: Float, y: Float, millis: Float) {
        restX += x
        restY += y
        restMillis = (restMillis + millis).coerceAtMost(MOST)
    }

    fun take(): InputEvent.Move? {
        val x = restX.toInt()
        val y = restY.toInt()
        restX -= x
        restY -= y
        if (x == 0 && y == 0) return null
        return InputEvent.Move(x, y, restMillis.roundToInt()).also { restMillis = 0f }
    }

    fun reset() {
        restX = 0f
        restY = 0f
        restMillis = 0f
    }

    companion object {
        /** What trembled in place and then goes far must not trail. */
        const val MOST = 100f
    }
}

/** Turns how far a finger went, in dp, into how far the pointer goes, in the PC's pixels. */
class PointerSpeed(private val sensitivity: () -> Float = { 1f }) {
    private val pixels = Pixels()

    fun move(dx: Float, dy: Float, millis: Long): InputEvent.Move? {
        val gain = gain(hypot(dx, dy) / millis.coerceAtLeast(1)) * sensitivity()
        // What is less than a pixel is kept for the next time, so slow moves get there.
        pixels.add(dx * gain, dy * gain, millis.coerceIn(0, LONGEST).toFloat())
        return pixels.take()
    }

    fun reset() = pixels.reset()

    companion object {
        const val SLOW = 1.2f
        const val FAST = 4f
        /** What a finger did before it moved again is not part of the move. */
        const val LONGEST = 40L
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

/** What two fingers that spread or close ask for. */
interface Zoom {
    /** Whether it would zoom now; otherwise two fingers only scroll. */
    fun allowed(): Boolean
    /** Wheel notches, in when positive. */
    fun by(notches: Int)
    /** The fingers are done with it. */
    fun done()
}

/** Who is told of the fingers on the pad. Positions are in dp, times in milliseconds. */
interface Fingers {
    fun down(id: Long, x: Float, y: Float, at: Long)
    fun move(id: Long, x: Float, y: Float, at: Long)
    fun up(id: Long, at: Long)
    /** The screen took the fingers away. */
    fun cancel()
}

/**
 * What the fingers on the pad mean. Positions are in dp, times in milliseconds.
 *
 * One finger moves the pointer and a tap clicks. Tap, then put the finger down again
 * and move: that drags. Two fingers tap for a right click, drag to scroll, and spread
 * or close to zoom. Three fingers tap for a middle click.
 */
class Touchpad(
    private val out: (InputEvent) -> Unit,
    /** Run something after a time; what it returns calls it off. */
    private val later: (Long, () -> Unit) -> (() -> Unit),
    private val dragStarted: () -> Unit = {},
    /** 1 is the usual way. */
    sensitivity: () -> Float = { 1f },
    /** `null` where two fingers cannot zoom. */
    private val zoom: () -> Zoom? = { null },
    /** Whether there is a middle button to click. */
    private val middle: () -> Boolean = { false },
) : Fingers {
    private class Finger(val landedX: Float, val landedY: Float, var x: Float, var y: Float, var at: Long) {
        /** Where it was when the second finger came: two are measured from there. */
        var startX = landedX
        var startY = landedY

        fun travelled() = hypot(x - landedX, y - landedY)
    }

    private enum class Mode { Idle, One, Move, Drag, Two, Scroll, Zoom, Three, Ignore }

    private val fingers = LinkedHashMap<Long, Finger>()
    private var mode = Mode.Idle
    private var primary = 0L
    private var downAt = 0L
    /** A tap whose click has not been sent: it may turn out to be the start of a drag. */
    private var waiting: (() -> Unit)? = null
    /** This touch came right after a tap. */
    private var afterTap = false
    /** One of the two fingers has moved, whatever it will turn out to be: no tap any more. */
    private var slid = false
    /** The zoom under way, and the distance its next notch is counted from. */
    private var zooming: Zoom? = null
    private var apart = 0f
    private val speed = PointerSpeed(sensitivity)
    private val wheel = Wheel()

    override fun down(id: Long, x: Float, y: Float, at: Long) {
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
                // From here on it is told how far they go, and how far apart.
                fingers.values.forEach {
                    it.startX = it.x
                    it.startY = it.y
                }
                slid = false
                mode = Mode.Two
            }
            // One more during the tap of three, also after one of them lifted.
            mode == Mode.Three -> mode = Mode.Ignore
            fingers.size == 3 && mode == Mode.Two && !slid && middle() -> mode = Mode.Three
            // A third finger, or one more while already busy with something else.
            fingers.size > 2 && (mode == Mode.Two || mode == Mode.Scroll || mode == Mode.Zoom) -> {
                zoomDone()
                mode = Mode.Ignore
            }
        }
    }

    override fun move(id: Long, x: Float, y: Float, at: Long) {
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
                speed.move(x - finger.landedX, y - finger.landedY, at - downAt)?.let(out)
            }
            Mode.Move, Mode.Drag -> if (id == primary) speed.move(dx, dy, millis)?.let(out)
            Mode.Two -> decide(finger, at)
            Mode.Zoom -> turn(at)
            Mode.Three -> if (finger.travelled() > SLOP) mode = Mode.Ignore
            // Each of the two fingers moves it by half: together, by what they moved.
            Mode.Scroll -> wheel.drag(dy / 2)?.let(out)
            Mode.Idle, Mode.Ignore -> Unit
        }
    }

    override fun up(id: Long, at: Long) {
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
            Mode.Two -> if (slid) {
                // Too little for a zoom, and the finger that is left can only scroll.
                mode = Mode.Scroll
            } else if (fingers.isEmpty() && at - downAt <= TWO_TAP_MS) {
                out(InputEvent.Click(MouseButton.Right))
            }
            Mode.Three -> if (fingers.isEmpty() && at - downAt <= TWO_TAP_MS) {
                out(InputEvent.Click(MouseButton.Middle))
            }
            Mode.Zoom -> {
                zoomDone()
                mode = Mode.Ignore
            }
            Mode.Scroll, Mode.Idle, Mode.Ignore -> Unit
        }
        if (fingers.isEmpty()) mode = Mode.Idle
    }

    /** The screen took the fingers away: let go, and click nothing more. */
    override fun cancel() {
        zoomDone()
        if (mode == Mode.Drag) out(InputEvent.Button(MouseButton.Left, false))
        waiting?.invoke()
        waiting = null
        afterTap = false
        fingers.clear()
        mode = Mode.Idle
    }

    /** Both fingers, once each has been heard of for this moment: they are told one after the other. */
    private fun both(at: Long): Pair<Finger, Finger>? =
        fingers.values.takeIf { it.size == 2 && it.all { f -> f.at == at } }?.let { it.first() to it.last() }

    /** Whether the two fingers scroll or zoom: what comes first, and a zoom if both do. */
    private fun decide(finger: Finger, at: Long) {
        if (finger.travelled() > SLOP) slid = true
        // The other one has lifted: there is nothing to pinch.
        if (fingers.size == 1) {
            if (slid) scroll((finger.y - finger.landedY) / 2)
            return
        }
        val (a, b) = both(at) ?: return
        val zoom = zoom()?.takeIf { it.allowed() }
        val before = hypot(a.startX - b.startX, a.startY - b.startY)
        val wentX = (a.x - a.startX + b.x - b.startX) / 2
        val wentY = (a.y - a.startY + b.y - b.startY) / 2
        when {
            zoom != null && abs(hypot(a.x - b.x, a.y - b.y) - before) >= ZOOM_SLOP -> {
                mode = Mode.Zoom
                zooming = zoom
                apart = before
                turn(at)
            }
            // Without a zoom to tell it from, either finger is enough, as it always was.
            hypot(wentX, wentY) > SLOP || zoom == null && slid -> scroll(wentY)
        }
    }

    private fun scroll(went: Float) {
        mode = Mode.Scroll
        wheel.drag(went)?.let(out)
    }

    private fun turn(at: Long) {
        val (a, b) = both(at) ?: return
        val notches = ((hypot(a.x - b.x, a.y - b.y) - apart) / ZOOM_NOTCH).toInt()
        if (notches == 0) return
        apart += notches * ZOOM_NOTCH
        zooming?.by(notches)
    }

    private fun zoomDone() {
        zooming?.done()
        zooming = null
    }

    private fun tapWasAClick() {
        if (!afterTap) return
        afterTap = false
        out(InputEvent.Click(MouseButton.Left))
    }

    companion object {
        /** A finger that moves less than this has not moved. */
        const val SLOP = 6f
        /** Two fingers this much closer or further apart zoom. */
        const val ZOOM_SLOP = 12f
        /** A notch of the wheel for every 24 dp between them. */
        const val ZOOM_NOTCH = 24f
        const val TAP_MS = 220L
        const val TWO_TAP_MS = 300L
        /** How long after a tap a second touch still turns it into a drag. */
        const val DRAG_WINDOW_MS = 170L
    }
}
