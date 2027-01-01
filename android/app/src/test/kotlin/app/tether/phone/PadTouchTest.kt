package app.tether.phone

import app.tether.phone.input.pad.ButtonSize
import app.tether.phone.input.pad.GamepadLayout
import app.tether.phone.input.pad.LeaveTouch
import app.tether.phone.input.pad.PadButton
import app.tether.phone.input.pad.PadState
import app.tether.phone.input.pad.PadTouch
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.cos
import kotlin.math.sin

/** What fingers do to the controller. Places are those of the drawing, 824 x 384. */
class PadTouchTest {
    private val leaves = mutableListOf<LeaveTouch>()
    private var opened = 0
    private val pad = PadTouch(
        GamepadLayout.of(824f, 384f, ButtonSize.Medium), leave = { leaves += it }, settings = { opened++ },
    )
    private val state get() = PadState(pad.keys, pad.sticks)
    private val buttons get() = state.buttons

    private fun down(finger: Long, x: Float, y: Float, at: Long = 0) = pad.down(finger, x, y, at)
    private fun tap(finger: Long, x: Float, y: Float, at: Long) {
        pad.down(finger, x, y, at)
        pad.up(finger, at + 40)
    }

    @Test
    fun the_numbers_go_both_ways() {
        val all = PadState(0xF7FF, 255, 1, -32_767, 32_767, -1, 12_345)
        assertEquals(all, PadState(all.keys, all.sticks))
        assertEquals(PadState(0x8000, 0, 0, 0, 0, 0, -32_768), PadState(PadState(0x8000, ry = -32_768).keys, PadState(ry = -32_768).sticks))
        assertEquals(PadState(), PadState(0, 0L))
    }

    @Test
    fun ten_fingers_at_once() {
        val places = listOf(
            90f to 52f, 216f to 52f, 334f to 52f, 412f to 52f, 490f to 52f, 608f to 52f, 734f to 52f,
            264f to 240f, 690f to 246f, 690f to 134f,
        )
        places.forEachIndexed { i, (x, y) -> down(i.toLong(), x, y) }
        val all = PadButton.LB or PadButton.RB or PadButton.BACK or PadButton.GUIDE or PadButton.START or
            PadButton.UP or PadButton.A or PadButton.Y
        assertEquals(PadState(all, lt = 255, rt = 255), state)
        // One more does nothing, also not when it is lifted.
        down(10, 746f, 190f)
        assertEquals(all, buttons)
        pad.up(10, 5)
        assertEquals(all, buttons)
        places.indices.forEach { pad.up(it.toLong(), 10) }
        assertEquals(PadState(), state)
        assertFalse(pad.busy)
    }

    @Test
    fun a_button_is_up_only_when_both_its_fingers_are() {
        down(1, 690f, 246f)
        down(2, 694f, 250f)
        pad.up(1, 10)
        assertEquals(PadButton.A, buttons)
        pad.up(2, 20)
        assertEquals(0, buttons)
        // A trigger alike: it is as far down as the finger that presses it most.
        down(1, 734f, 40f)
        down(2, 734f, 50f)
        pad.move(1, 734f, 40f + 56f)
        assertEquals(255, state.rt)
        pad.up(2, 30)
        assertEquals(0, state.rt)
    }

    @Test
    fun a_and_b_go_together_and_a_finger_slides_from_a_to_x() {
        down(1, 690f, 246f)
        down(2, 746f, 190f)
        assertEquals(PadButton.A or PadButton.B, buttons)
        pad.up(2, 10)
        pad.move(1, 640f, 195f)
        assertEquals(PadButton.X, buttons)
        // On over the edge of the plate, over the right stick: still what it landed on.
        pad.move(1, 560f, 200f)
        assertEquals(PadButton.X, buttons)
        assertEquals(0, state.rx)
        pad.up(1, 20)
        assertEquals(PadState(), state)
    }

    @Test
    fun between_two_buttons_the_nearer_one_is_pressed_and_it_does_not_flicker() {
        down(1, 690f + 28f, 190f + 30f)
        assertEquals(PadButton.A, buttons)
        pad.move(1, 690f + 31f, 190f + 30f)
        assertEquals(PadButton.A, buttons)
        pad.move(1, 690f + 36f, 190f + 30f)
        assertEquals(PadButton.B, buttons)
        pad.up(1, 10)
        down(1, 690f + 30f, 190f + 28f)
        assertEquals(PadButton.B, buttons)
    }

    @Test
    fun the_d_pad_has_eight_directions_and_a_dead_middle() {
        val want = listOf(
            PadButton.RIGHT, PadButton.RIGHT or PadButton.DOWN, PadButton.DOWN, PadButton.DOWN or PadButton.LEFT,
            PadButton.LEFT, PadButton.LEFT or PadButton.UP, PadButton.UP, PadButton.UP or PadButton.RIGHT,
        )
        for (each in 0 until 8) {
            for (off in listOf(-20, 0, 20)) {
                val angle = Math.toRadians(each * 45.0 + off)
                down(1, 264f + 50 * cos(angle).toFloat(), 284f + 50 * sin(angle).toFloat())
                assertEquals("$each, $off degrees off", want[each], buttons)
                pad.up(1, 10)
            }
        }
        down(1, 264f + 11f, 284f)
        assertEquals(0, buttons)
        assertTrue(pad.busy)
        // Round it in one go, through every direction.
        val seen = mutableListOf<Int>()
        for (degrees in 0..359 step 3) {
            val angle = Math.toRadians(degrees.toDouble())
            pad.move(1, 264f + 90 * cos(angle).toFloat(), 284f + 90 * sin(angle).toFloat())
            if (seen.lastOrNull() != buttons) seen += buttons
        }
        assertEquals(want + PadButton.RIGHT, seen)
        // Two fingers on both sides of it: neither.
        pad.move(1, 264f + 50f, 284f)
        down(2, 264f - 50f, 284f)
        assertEquals(0, buttons)
    }

    @Test
    fun a_stick_starts_where_the_thumb_lands_and_a_full_push_is_48_from_there() {
        down(1, 100f, 250f)
        assertEquals(PadState(), state)
        assertEquals(listOf(100f, 250f), listOf(pad.stickX(0), pad.stickY(0)))
        pad.move(1, 124f, 250f)
        assertEquals(16_384, state.lx)
        assertEquals(0, state.ly)
        // Up is positive.
        pad.move(1, 100f, 250f - 48f)
        assertEquals(PadState(ly = 32_767), state)
        // No further than a full push, in any direction.
        pad.move(1, 100f + 300f, 250f + 300f)
        assertEquals(23_170, state.lx)
        assertEquals(-23_170, state.ly)
        pad.up(1, 500)
        assertEquals(PadState(), state)
        assertEquals(listOf(134f, 190f), listOf(pad.stickX(0), pad.stickY(0)))
        // The right one has its own.
        down(2, 480f, 150f)
        pad.move(2, 480f - 48f, 150f)
        assertEquals(PadState(rx = -32_767), state)
    }

    @Test
    fun the_feel_makes_the_way_shorter_or_longer() {
        for ((feel, way) in listOf(0.5f to 96f, 1f to 48f, 1.5f to 32f)) {
            pad.feel = feel
            down(1, 200f, 150f)
            pad.move(1, 200f + way / 2, 150f)
            assertEquals("$feel", 16_384, state.lx)
            pad.move(1, 200f + way, 150f)
            assertEquals("$feel", 32_767, state.lx)
            pad.up(1, 1_000)
        }
    }

    @Test
    fun a_second_thumb_on_a_stick_changes_nothing() {
        down(1, 100f, 200f)
        pad.move(1, 148f, 200f)
        down(2, 350f, 150f)
        pad.move(2, 300f, 150f)
        assertEquals(PadState(lx = 32_767), state)
        pad.up(2, 500)
        assertEquals(PadState(lx = 32_767), state)
        pad.up(1, 600)
        assertEquals(PadState(), state)
    }

    @Test
    fun tapped_twice_and_held_a_stick_clicks_and_still_moves() {
        for ((x, button) in listOf(134f to PadButton.L3, 560f to PadButton.R3)) {
            tap(1, x, 190f, at = 1_000)
            assertEquals(0, buttons)
            pad.down(1, x + 5f, 195f, 1_150)
            assertEquals(button, buttons)
            pad.move(1, x + 5f - 48f, 195f)
            assertEquals(button, buttons)
            assertEquals(-32_767, if (x < 400) state.lx else state.rx)
            pad.up(1, 5_000)
            assertEquals(PadState(), state)
        }
    }

    @Test
    fun a_thumb_that_only_comes_back_does_not_click_the_stick() {
        // Later than a second tap.
        tap(1, 134f, 190f, at = 0)
        pad.down(1, 134f, 190f, 400)
        assertEquals(0, buttons)
        // The first was a push and not a tap, be it of the hand or of time.
        pad.move(1, 180f, 190f)
        pad.up(1, 450)
        pad.down(1, 134f, 190f, 500)
        assertEquals(0, buttons)
        pad.up(1, 900)
        pad.down(1, 134f, 190f, 950)
        assertEquals(0, buttons)
        pad.up(1, 990)
        // Somewhere else.
        pad.down(1, 300f, 120f, 1_050)
        assertEquals(0, buttons)
    }

    @Test
    fun a_trigger_is_full_at_once_and_sliding_down_eases_it() {
        down(1, 734f, 40f)
        assertEquals(255, state.rt)
        pad.move(1, 734f, 40f + 28f)
        assertEquals(128, state.rt)
        pad.move(1, 700f, 40f + 56f)
        assertEquals(0, state.rt)
        // Far below, over the plate: nothing else is pressed.
        pad.move(1, 690f, 246f)
        assertEquals(PadState(), state)
        pad.move(1, 734f, 40f + 14f)
        assertEquals(191, state.rt)
        pad.move(1, 734f, 20f)
        assertEquals(255, state.rt)
        pad.up(1, 10)
        assertEquals(0, state.rt)
        down(1, 90f, 60f)
        assertEquals(PadState(lt = 255), state)
    }

    @Test
    fun cancel_lets_go_of_everything_and_what_still_lies_there_does_nothing() {
        down(1, 134f, 190f)
        pad.move(1, 180f, 190f)
        down(2, 690f, 246f)
        down(3, 734f, 52f)
        down(4, 264f, 240f)
        pad.cancel()
        assertEquals(PadState(), state)
        assertFalse(pad.busy)
        pad.move(1, 100f, 100f)
        pad.move(2, 746f, 190f)
        assertEquals(PadState(), state)
        pad.up(1, 10)
        // Not the second tap of anything.
        pad.down(1, 134f, 190f, 20)
        assertEquals(PadState(), state)
    }

    @Test
    fun another_layout_lets_go_too() {
        down(1, 690f, 246f)
        pad.layout = GamepadLayout.of(740f, 360f, ButtonSize.Large)
        assertEquals(PadState(), state)
    }

    @Test
    fun leave_and_settings_sleep_while_anything_is_held() {
        down(1, 134f, 190f)
        down(2, 384f, 332f)
        down(3, 440f, 332f)
        pad.up(3, 10)
        pad.up(1, 20)
        // Also not once the others are gone.
        pad.up(2, 30)
        assertEquals(emptyList<LeaveTouch>(), leaves)
        assertEquals(0, opened)

        down(1, 440f, 332f)
        assertFalse(pad.busy)
        assertEquals(0, opened)
        pad.up(1, 40)
        assertEquals(1, opened)
        down(1, 384f, 332f)
        pad.up(1, 50)
        assertEquals(listOf(LeaveTouch.Began, LeaveTouch.Lifted), leaves)
        assertEquals(PadState(), state)
    }

    @Test
    fun the_cross_is_let_go_by_sliding_away_and_by_playing_on() {
        down(1, 384f, 332f)
        pad.move(1, 390f, 340f)
        assertEquals(listOf(LeaveTouch.Began), leaves)
        pad.move(1, 384f, 250f)
        assertEquals(listOf(LeaveTouch.Began, LeaveTouch.Gone), leaves)
        pad.up(1, 10)
        leaves.clear()
        down(1, 384f, 332f)
        down(2, 690f, 246f)
        assertEquals(PadButton.A, buttons)
        assertEquals(listOf(LeaveTouch.Began, LeaveTouch.Gone), leaves)
        pad.up(1, 20)
        assertEquals(2, leaves.size)
        // Slid off the settings, nothing opens.
        pad.up(2, 30)
        down(1, 440f, 332f)
        pad.move(1, 500f, 300f)
        pad.up(1, 40)
        assertEquals(0, opened)
    }

    @Test
    fun a_press_is_felt_once_and_moving_a_stick_is_not() {
        down(1, 134f, 190f)
        pad.move(1, 150f, 190f)
        assertEquals(0, pad.presses)
        down(2, 690f, 246f)
        assertEquals(1, pad.presses)
        pad.move(2, 634f, 190f)
        assertEquals(2, pad.presses)
        down(3, 734f, 40f)
        assertEquals(3, pad.presses)
        // Eased off and back: that is no press.
        pad.move(3, 734f, 96f)
        pad.move(3, 734f, 40f)
        listOf(1L, 2L, 3L).forEach { pad.up(it, 10) }
        assertEquals(3, pad.presses)
    }
}
