package app.tether.phone.ui.pad

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.tether.phone.input.Motion
import app.tether.phone.input.pad.Clock
import app.tether.phone.input.pad.GamepadLayout
import app.tether.phone.input.pad.GamepadSettings
import app.tether.phone.input.pad.LeaveTouch
import app.tether.phone.input.pad.PadAim
import app.tether.phone.input.pad.PadPart
import app.tether.phone.input.pad.PadSession
import app.tether.phone.input.pad.PadTouch
import app.tether.phone.input.pad.padAxis
import app.tether.phone.input.pad.padSticks
import app.tether.phone.input.pad.withinOne

/**
 * Everything the two hands do on the page, and the way of it to the session: straight from the
 * touch, without waiting for a frame or for anything to be composed. On the main thread only.
 */
@Stable
class PadHands(
    layout: GamepadLayout,
    /** Milliseconds, the same as those of touches. */
    private val clock: Clock,
    private val motion: Motion? = null,
    /** A button went down: let it be felt. */
    private val tick: () -> Unit = {},
    /** The finger on the cross was lifted too early. */
    private val leaveLater: () -> Unit = {},
    private val openSettings: () -> Unit = {},
) {
    val touch = PadTouch(layout, leave = ::leave, settings = { openSettings() })
    private val aim = PadAim()

    var settings = GamepadSettings()
        set(value) {
            field = value
            touch.feel = value.feel / 100f
            aimWhileHeld()
        }

    /** Where all of it goes; `null` while the page is not seen. */
    var session: PadSession? = null
        set(value) {
            field = value
            value?.set(keys, sticks)
        }

    /** Changes with everything that is drawn. To be read while drawing, never while composing. */
    var drawn by mutableIntStateOf(0)
        private set
    /** Something of the controller is held: the small buttons sleep. */
    var busy by mutableStateOf(false)
        private set
    /** A finger is on the cross. */
    var leaving by mutableStateOf(false)
        private set
    /** When a finger was last there. */
    var touchedAt = clock.now()
        private set
    /** Goes to false when the page was not touched for a long time. */
    var awake by mutableStateOf(true)

    private var keys = 0
    private var sticks = 0L
    /** Pressed by a screen reader, which has no finger to hold. */
    private var read = 0
    private var aiming = false
    private var felt = 0

    fun down(finger: Long, x: Float, y: Float, at: Long) {
        touch.down(finger, touch.layout.x(x), touch.layout.y(y), at)
        told()
    }

    fun move(finger: Long, x: Float, y: Float) {
        touch.move(finger, touch.layout.x(x), touch.layout.y(y))
        told()
    }

    fun up(finger: Long, at: Long) {
        touch.up(finger, at)
        told()
    }

    /** The page is there again, or for the first time: that counts as a touch. */
    fun woken() {
        touchedAt = clock.now()
        awake = true
    }

    /** Everything is let go: the page is covered or left, or Android took the touch away. */
    fun cancel() {
        touch.cancel()
        read = 0
        session?.letGo()
        told()
    }

    fun laidOut(layout: GamepadLayout) {
        if (layout === touch.layout) return
        touch.layout = layout
        told()
    }

    fun read(keys: Int) {
        read = keys
        told()
    }

    private fun leave(what: LeaveTouch) {
        leaving = what == LeaveTouch.Began
        if (what == LeaveTouch.Lifted) leaveLater()
    }

    private fun told() {
        touchedAt = clock.now()
        if (!awake) awake = true
        aimWhileHeld()
        send()
        // Only now what is seen and felt.
        drawn++
        if (busy != touch.busy) busy = touch.busy
        if (felt != touch.presses) {
            felt = touch.presses
            if (settings.tick) tick()
        }
    }

    private fun send() {
        keys = touch.keys or read
        sticks = touch.sticks
        if (aim.x != 0f || aim.y != 0f) {
            val x = touch.pushX(1) + aim.x
            val y = touch.pushY(1) + aim.y
            val shorter = withinOne(x, y)
            sticks = (sticks and LEFT_STICK) or padSticks(0, 0, padAxis(x * shorter), padAxis(-y * shorter))
        }
        session?.set(keys, sticks)
    }

    /** The gyroscope listens only as long as a finger is on LT. */
    private fun aimWhileHeld() {
        val wanted = settings.aim && motion?.there == true && touch.touches(PadPart.LT)
        if (wanted == aiming) return
        aiming = wanted
        if (wanted) {
            motion.start { rates, gravity, _ ->
                if (!aiming) return@start
                aim.turned(rates, gravity, touch.feel)
                send()
            }
        } else {
            motion?.stop()
            aim.rest()
        }
    }

    private companion object {
        const val LEFT_STICK = -1L shl 32
    }
}
