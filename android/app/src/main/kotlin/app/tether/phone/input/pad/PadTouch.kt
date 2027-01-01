package app.tether.phone.input.pad

import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.hypot
import kotlin.math.roundToInt

/** What became of a finger on the cross that leaves the page. */
enum class LeaveTouch {
    Began,
    /** It was lifted again. */
    Lifted,
    /** It slid away, or something of the controller was touched as well. */
    Gone,
}

/**
 * What the fingers on the page do to the controller. Places are those of the [layout], times are
 * milliseconds. Not for several threads, and nothing here is made anew for a touch.
 *
 * A finger belongs to what it landed on until it is lifted.
 */
class PadTouch(
    layout: GamepadLayout,
    /** 1 is a full push after [FULL_PUSH]. */
    var feel: Float = 1f,
    /** The cross and the button of the settings. They sleep while anything else is held. */
    private val leave: (LeaveTouch) -> Unit = {},
    private val settings: () -> Unit = {},
) {
    var layout = layout
        set(value) {
            if (value === field) return
            // What was under a finger is somewhere else now.
            cancel()
            field = value
        }

    /** The two numbers of [PadState]. */
    var keys = 0
        private set
    var sticks = 0L
        private set

    /** One more with each press that is to be felt. */
    var presses = 0
        private set

    /** Something of the controller is held. */
    var busy = false
        private set

    private val id = LongArray(FINGERS) { NOBODY }
    private val part = arrayOfNulls<PadPart>(FINGERS)
    /** Where it landed: what the trigger goes by. */
    private val landedY = FloatArray(FINGERS)
    /** The buttons under it, or how far it presses its trigger. */
    private val held = IntArray(FINGERS)

    /** The finger on each stick, left and right. */
    private val on = IntArray(2) { -1 }
    private val fromX = FloatArray(2)
    private val fromY = FloatArray(2)
    private val pushX = FloatArray(2)
    private val pushY = FloatArray(2)
    private val clicked = BooleanArray(2)
    private val landedAt = LongArray(2)
    private val farthest = FloatArray(2)
    /** The last short tap on each stick. */
    private val tapAt = LongArray(2) { NEVER }
    private val tapX = FloatArray(2)
    private val tapY = FloatArray(2)

    // What is drawn. A side is 0 for the left stick and 1 for the right one.
    fun stickHeld(side: Int) = on[side] >= 0
    fun stickX(side: Int) = if (on[side] >= 0) fromX[side] else if (side == 0) layout.leftStickX else layout.rightStickX
    fun stickY(side: Int) = if (on[side] >= 0) fromY[side] else if (side == 0) layout.leftStickY else layout.rightStickY
    /** -1 to 1, to the right and down. */
    fun pushX(side: Int) = pushX[side]
    fun pushY(side: Int) = pushY[side]

    fun touches(which: PadPart): Boolean {
        for (i in 0 until FINGERS) if (id[i] != NOBODY && part[i] == which) return true
        return false
    }

    fun down(finger: Long, x: Float, y: Float, at: Long) {
        if (slot(finger) >= 0) return
        val i = slot(NOBODY)
        if (i < 0) return
        val where = layout.at(x, y) ?: return
        val small = where == PadPart.Leave || where == PadPart.Settings
        // Asleep: such a finger does nothing, also not once the others are gone.
        if (small && (busy || touches(PadPart.Leave) || touches(PadPart.Settings))) return
        if (!small) drop(LeaveTouch.Gone)
        id[i] = finger
        part[i] = where
        landedY[i] = y
        held[i] = 0
        when (where) {
            PadPart.LeftStick -> land(0, i, x, y, at)
            PadPart.RightStick -> land(1, i, x, y, at)
            PadPart.LT, PadPart.RT -> {
                held[i] = FULL
                presses++
            }
            PadPart.LB -> held[i] = PadButton.LB
            PadPart.RB -> held[i] = PadButton.RB
            PadPart.Back -> held[i] = PadButton.BACK
            PadPart.Start -> held[i] = PadButton.START
            PadPart.Guide -> held[i] = PadButton.GUIDE
            PadPart.Dpad -> held[i] = direction(x, y, 0)
            PadPart.Face -> held[i] = face(x, y, 0)
            PadPart.Leave -> leave(LeaveTouch.Began)
            PadPart.Settings -> Unit
        }
        update()
    }

    fun move(finger: Long, x: Float, y: Float) {
        val i = slot(finger)
        if (i < 0) return
        when (part[i]) {
            PadPart.LeftStick -> push(0, i, x, y)
            PadPart.RightStick -> push(1, i, x, y)
            PadPart.LT, PadPart.RT -> {
                val eased = (y - landedY[i]).coerceIn(0f, TRIGGER_WAY) / TRIGGER_WAY
                held[i] = (FULL * (1 - eased)).roundToInt()
            }
            PadPart.Dpad -> held[i] = direction(x, y, held[i])
            PadPart.Face -> held[i] = face(x, y, held[i])
            PadPart.Leave, PadPart.Settings -> {
                val middle = if (part[i] == PadPart.Leave) layout.leaveX else layout.settingsX
                if (abs(x - middle) > SMALL_AWAY || abs(y - layout.smallY) > SMALL_AWAY) drop(LeaveTouch.Gone)
            }
            else -> return
        }
        update()
    }

    fun up(finger: Long, at: Long) {
        val i = slot(finger)
        if (i < 0) return
        val where = part[i]
        free(i)
        if (where == PadPart.LeftStick) lift(0, i, at)
        if (where == PadPart.RightStick) lift(1, i, at)
        update()
        if (where == PadPart.Leave) leave(LeaveTouch.Lifted)
        if (where == PadPart.Settings) settings()
    }

    /** Everything is let go. Fingers that are still there do nothing more until they are lifted. */
    fun cancel() {
        drop(LeaveTouch.Gone)
        for (i in 0 until FINGERS) free(i)
        for (side in 0..1) {
            rest(side)
            tapAt[side] = NEVER
        }
        update()
    }

    private fun slot(finger: Long): Int {
        for (i in 0 until FINGERS) if (id[i] == finger) return i
        return -1
    }

    private fun free(i: Int) {
        id[i] = NOBODY
        part[i] = null
        held[i] = 0
    }

    /** The finger on one of the two small buttons does nothing any more. */
    private fun drop(why: LeaveTouch) {
        for (i in 0 until FINGERS) {
            val where = part[i]
            if (where != PadPart.Leave && where != PadPart.Settings) continue
            free(i)
            if (where == PadPart.Leave) leave(why)
        }
    }

    private fun land(side: Int, i: Int, x: Float, y: Float, at: Long) {
        // One thumb is on it already: this one does nothing.
        if (on[side] >= 0) return
        on[side] = i
        fromX[side] = x
        fromY[side] = y
        landedAt[side] = at
        farthest[side] = 0f
        clicked[side] = at - tapAt[side] <= SECOND_TAP_MS && hypot(x - tapX[side], y - tapY[side]) <= SECOND_TAP_NEAR
        tapAt[side] = NEVER
    }

    private fun push(side: Int, i: Int, x: Float, y: Float) {
        if (on[side] != i) return
        val dx = x - fromX[side]
        val dy = y - fromY[side]
        farthest[side] = maxOf(farthest[side], hypot(dx, dy))
        val px = dx * feel / FULL_PUSH
        val py = dy * feel / FULL_PUSH
        val shorter = withinOne(px, py)
        pushX[side] = px * shorter
        pushY[side] = py * shorter
    }

    private fun lift(side: Int, i: Int, at: Long) {
        if (on[side] != i) return
        if (!clicked[side] && at - landedAt[side] <= TAP_MS && farthest[side] <= TAP_MOVES) {
            tapAt[side] = at
            tapX[side] = fromX[side]
            tapY[side] = fromY[side]
        }
        rest(side)
    }

    private fun rest(side: Int) {
        on[side] = -1
        pushX[side] = 0f
        pushY[side] = 0f
        clicked[side] = false
    }

    /** One of eight, or nothing in the middle. Between two it stays a little longer with the one it [was]. */
    private fun direction(x: Float, y: Float, was: Int): Int {
        val dx = x - layout.dpadX
        val dy = y - layout.dpadY
        if (hypot(dx, dy) < GamepadLayout.DPAD_DEAD) return 0
        val angle = atan2(dy, dx) * 180f / Math.PI.toFloat()
        val nearest = (angle / 45f).roundToInt().mod(8)
        for (each in 0 until 8) {
            if (DIRECTIONS[each] != was) continue
            var off = abs(angle - each * 45f) % 360f
            if (off > 180f) off = 360f - off
            if (off <= 22.5f + STAYS_DEGREES) return was
        }
        return DIRECTIONS[nearest]
    }

    /** The nearest of A, B, X and Y; between two it stays a little longer with the one it [was]. */
    private fun face(x: Float, y: Float, was: Int): Int {
        val dx = x - layout.faceX
        val dy = y - layout.faceY
        val best = if (abs(dx) > abs(dy)) {
            if (dx > 0) PadButton.B else PadButton.X
        } else {
            if (dy > 0) PadButton.A else PadButton.Y
        }
        if (was == 0 || best == was) return best
        return if (towards(best, dx, dy) - towards(was, dx, dy) > STAYS) best else was
    }

    private fun towards(button: Int, dx: Float, dy: Float) = when (button) {
        PadButton.B -> dx
        PadButton.X -> -dx
        PadButton.A -> dy
        else -> -dy
    }

    private fun update() {
        var buttons = 0
        var lt = 0
        var rt = 0
        var any = false
        for (i in 0 until FINGERS) {
            if (id[i] == NOBODY) continue
            when (part[i]) {
                PadPart.LT -> lt = maxOf(lt, held[i])
                PadPart.RT -> rt = maxOf(rt, held[i])
                PadPart.Leave, PadPart.Settings -> continue
                else -> buttons = buttons or held[i]
            }
            any = true
        }
        busy = any
        if (clicked[0]) buttons = buttons or PadButton.L3
        if (clicked[1]) buttons = buttons or PadButton.R3
        buttons = withoutOpposites(buttons)
        if (buttons and (keys ushr 16).inv() != 0) presses++
        keys = padKeys(buttons, lt, rt)
        sticks = padSticks(padAxis(pushX[0]), padAxis(-pushY[0]), padAxis(pushX[1]), padAxis(-pushY[1]))
    }

    companion object {
        // What to change when it does not feel right in the hand. Lengths are dp of the drawing.

        /** From where the thumb landed to a full push, at a feel of 100 %. */
        const val FULL_PUSH = 48f
        /** Down from where the finger landed until the trigger is quite let go. */
        const val TRIGGER_WAY = 56f
        /** A stick's first tap is this short and moves no further... */
        const val TAP_MS = 200L
        const val TAP_MOVES = 14f
        /** ...and the second comes this soon after it, and this near to it. */
        const val SECOND_TAP_MS = 250L
        const val SECOND_TAP_NEAR = 56f
        /** How much further than half way a finger slides before the next button takes over. */
        private const val STAYS = 4f
        private const val STAYS_DEGREES = 4f
        /** From the middle of a small button to where a finger has left it. */
        private const val SMALL_AWAY = 40f

        private const val FULL = 255
        private const val FINGERS = 10
        private const val NOBODY = Long.MIN_VALUE
        private const val NEVER = Long.MIN_VALUE / 2

        /** From the right on, as angles go on a screen. */
        private val DIRECTIONS = intArrayOf(
            PadButton.RIGHT, PadButton.RIGHT or PadButton.DOWN, PadButton.DOWN, PadButton.DOWN or PadButton.LEFT,
            PadButton.LEFT, PadButton.LEFT or PadButton.UP, PadButton.UP, PadButton.UP or PadButton.RIGHT,
        )
    }
}

/** No D-pad goes left and right at once: two fingers on both, and it goes neither way. */
internal fun withoutOpposites(buttons: Int): Int {
    var left = buttons
    if (left and SIDEWAYS == SIDEWAYS) left = left and SIDEWAYS.inv()
    if (left and UPRIGHT == UPRIGHT) left = left and UPRIGHT.inv()
    return left
}

internal const val SIDEWAYS = PadButton.LEFT or PadButton.RIGHT
internal const val UPRIGHT = PadButton.UP or PadButton.DOWN
