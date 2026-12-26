package app.tether.phone.input

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlin.math.hypot

/** The sensors that say how the phone is turned. They run from [start] to [stop] and not otherwise. */
interface Motion {
    /** Whether this phone has them. */
    val there: Boolean

    /**
     * [turned] gets the turning in radians a second, gravity, and when that was in nanoseconds; the
     * axes are the screen's, as it is turned now. `false` when the phone refuses.
     */
    fun start(turned: (rates: FloatArray, gravity: FloatArray, nanos: Long) -> Unit): Boolean

    /** The phone has turned its screen: go by its new axes. */
    fun screenTurned()

    fun stop()
}

/**
 * The pointer that follows the phone, while [moving]. All of it happens on the main thread.
 *
 * It starts and stops by [AirTouch]; [end] is for everything that takes the phone, the page or
 * the PC away from it.
 */
class AirMouse(private val motion: Motion, private val clock: () -> Long) {
    /** Where what it does goes. */
    var out: (InputEvent) -> Unit = {}

    /** The person's switch. */
    var on = false
        set(value) {
            if (field && !value) end()
            field = value
        }

    var settings = AirSettings()
        set(value) {
            if (value.move != field.move) stop()
            field = value
        }

    private val pointer = AirPointer { settings.speed / 100f }
    private val _moving = MutableStateFlow(false)
    val moving: StateFlow<Boolean> = _moving.asStateFlow()

    /** It was started without a finger on it, as a screen reader does in Hold: then no finger is there to let go. */
    var loose = false
        private set

    /** Until then the pointer waits. */
    private var quietUntil = Long.MIN_VALUE
    private var liftedAt = 0L

    /** When the pointer last moved, or it was started. */
    private var steppedAt = 0L

    /** The pointer waits for as long as this is set. */
    var paused = false

    fun start(loose: Boolean = false) {
        if (!on || _moving.value) return
        this.loose = loose
        pointer.reset()
        steppedAt = clock()
        _moving.value = motion.start(::turned)
    }

    fun stop() {
        if (!_moving.value) return
        _moving.value = false
        motion.stop()
    }

    /** How often [end] was called: a tap that began before it is none. */
    var ended = 0
        private set

    /** Stop, and let go of what it may hold. */
    fun end() {
        ended++
        stop()
        if (on) MouseButton.entries.forEach { out(InputEvent.Button(it, false)) }
    }

    /** A finger came or went: it would shake the pointer off what it is to click. */
    fun quiet(millis: Long) {
        quietUntil = maxOf(quietUntil, clock() + millis)
    }

    /** A finger beside the circle lifted. That may be a click, but the pad only knows after [millis]. */
    fun lifted(millis: Long) {
        liftedAt = clock()
        quiet(millis + QUIET_MS)
    }

    /** The PC is told this, whoever it is from. */
    fun heard(event: InputEvent) {
        when {
            !_moving.value -> Unit
            // Pressing a button and letting it go gives the phone a jolt.
            event is InputEvent.Button -> quiet(QUIET_MS)
            // The click is out: no need to wait for it any longer.
            event is InputEvent.Click -> quietUntil = minOf(quietUntil, liftedAt + QUIET_MS)
        }
    }

    /** With the screen direction a phone is held anew. A finger that holds the circle means the phone in the hand. */
    fun screenTurned() {
        if (!_moving.value || settings.move != AirMove.Toggle) return
        motion.screenTurned()
        pointer.reset()
    }

    private fun turned(rates: FloatArray, gravity: FloatArray, nanos: Long) {
        if (!_moving.value) return
        val now = clock()
        // The phone was put down: neither the sensor nor the screen is to run until the battery is empty.
        if (settings.move == AirMove.Toggle && now - steppedAt >= PUT_DOWN_MS) return stop()
        if (paused || now < quietUntil) return pointer.skip(gravity)
        pointer.move(rates, gravity, nanos)?.let {
            steppedAt = now
            out(it)
        }
    }

    companion object {
        /** From the landing of a finger or the press of a button on, nothing moves for this long. */
        const val QUIET_MS = 60L

        /** Toggle ends by itself when the pointer has not moved for this long. */
        const val PUT_DOWN_MS = 120_000L
    }
}

/**
 * The fingers on the touch area while there is a [circle] on it. The ones that land there
 * are the air mouse's, all others go to [pad] as always. Times and places as in [Fingers].
 */
class AirTouch(
    private val air: AirMouse,
    private val pad: Fingers,
    /** Whether a place is on the circle; never while the air mouse is off. */
    private val circle: (Float, Float) -> Boolean,
) : Fingers {
    private class Finger(val landedX: Float, val landedY: Float, val at: Long) {
        var x = landedX
        var y = landedY
        fun moved() = hypot(x - landedX, y - landedY) > Touchpad.SLOP
    }

    /** On the circle. */
    private val own = LinkedHashMap<Long, Finger>()
    /** On the pad: when it landed. */
    private val others = HashMap<Long, Finger>()
    /** Beside the circle, right after one on it: together they may be a tap with two fingers. */
    private var second: Pair<Long, Finger>? = null
    private var firstAt = 0L
    /** How many fingers this may be a tap of; 0 when it is none. */
    private var tap = 0
    private var endedBefore = 0

    private val hold get() = air.settings.move == AirMove.Hold
    private val screen get() = air.settings.click == AirClick.Screen

    override fun down(id: Long, x: Float, y: Float, at: Long) {
        val finger = Finger(x, y, at)
        val onCircle = circle(x, y)
        when {
            own.isEmpty() && second == null && onCircle -> {
                own[id] = finger
                firstAt = at
                // Going without a finger, it is stopped by one: that is no tap to click with.
                tap = if (hold && air.moving.value) 0 else 1
                endedBefore = air.ended
                takeBack(at)
                air.quiet(AirMouse.QUIET_MS)
                if (hold) air.start() else air.paused = true
            }
            tap == 1 && others.isEmpty() && at - firstAt <= Touchpad.TWO_TAP_MS -> {
                tap = 2
                air.quiet(AirMouse.QUIET_MS)
                if (onCircle) own[id] = finger else second = id to finger
            }
            else -> {
                tap = 0
                settleSecond()
                if (onCircle && own.isNotEmpty()) own[id] = finger else toPad(id, finger)
            }
        }
    }

    private fun toPad(id: Long, finger: Finger) {
        others[id] = finger
        if (air.on) air.quiet(AirMouse.QUIET_MS)
        pad.down(id, finger.landedX, finger.landedY, finger.at)
    }

    /** Of two fingers that tap together the one beside the circle may have come first: the pad forgets it. */
    private fun takeBack(at: Long) {
        val (id, finger) = others.entries.singleOrNull() ?: return
        if (finger.moved() || at - finger.at > Touchpad.TWO_TAP_MS) return
        pad.cancel()
        others.clear()
        second = id to finger
        firstAt = finger.at
        tap = 2
    }

    /** The finger beside the circle does something of its own. */
    private fun settleSecond() {
        val (id, finger) = second ?: return
        second = null
        tap = 0
        air.paused = !hold && own.isNotEmpty()
        toPad(id, finger)
    }

    override fun move(id: Long, x: Float, y: Float, at: Long) {
        (own[id] ?: others[id] ?: second?.takeIf { it.first == id }?.second)?.let {
            it.x = x
            it.y = y
        }
        val finger = own[id]
        if (finger != null) {
            // In Toggle a tap may slide, as on any button; with two fingers it may not.
            if (finger.moved() && (hold || tap == 2)) tap = 0
            return
        }
        val beside = second
        if (beside?.first == id) {
            if (!beside.second.moved() && at - firstAt <= Touchpad.TWO_TAP_MS) return
            settleSecond()
        }
        pad.move(id, x, y, at)
    }

    override fun up(id: Long, at: Long) {
        val finger = own.remove(id)
        when {
            finger != null -> Unit
            second?.first == id && at - firstAt <= Touchpad.TWO_TAP_MS -> second = null
            else -> {
                settleSecond()
                val other = others.remove(id)
                // Until the pad has made up its mind, and sent the click.
                if (air.on && other != null && !other.moved() && at - other.at <= Touchpad.TWO_TAP_MS) {
                    air.lifted(Touchpad.DRAG_WINDOW_MS)
                }
                pad.up(id, at)
                return
            }
        }
        if (own.isNotEmpty() || second != null) {
            // The other finger of the tap is about to lift too.
            if (tap == 2) air.quiet(Touchpad.TWO_TAP_MS - (at - firstAt))
            if (own.isEmpty() && hold) air.stop()
            return
        }
        air.paused = false
        if (hold) air.stop()
        val fingers = if (air.ended == endedBefore) tap else 0
        tap = 0
        when {
            fingers == 1 && !hold -> if (finger != null && circle(finger.x, finger.y)) toggle()
            !screen || !air.on -> Unit
            fingers == 1 && at - firstAt < TAP_MS -> air.out(InputEvent.Click(MouseButton.Left))
            fingers == 2 && at - firstAt <= Touchpad.TWO_TAP_MS -> air.out(InputEvent.Click(MouseButton.Right))
        }
    }

    private fun toggle() = if (air.moving.value) air.stop() else air.start()

    override fun cancel() {
        if (own.isNotEmpty() && hold) air.stop()
        own.clear()
        others.clear()
        second = null
        tap = 0
        air.paused = false
        pad.cancel()
    }

    companion object {
        /** A tap on the circle is shorter than this. */
        const val TAP_MS = 200L
    }
}
