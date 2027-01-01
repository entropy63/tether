package app.tether.phone

import android.view.Surface
import app.tether.phone.input.AndroidMotion
import app.tether.phone.input.pad.PadAim
import app.tether.phone.input.pad.PadShake
import app.tether.phone.input.pad.Shaker
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.sin

/** A phone's vibrator that only remembers. */
class FakeShaker(override val scales: Boolean = true) : Shaker {
    val calls = CopyOnWriteArrayList<Int>()
    override fun shake(strength: Int) { calls += strength }
    override fun stop() { calls += 0 }
}

/** What the game asks, and what the phone does of it. */
class PadShakeTest {
    private var now = 5_000L
    private fun shake(shaker: Shaker) = PadShake(shaker) { now * 1_000_000 }

    @Test
    fun the_stronger_of_the_large_motor_and_half_the_small_one() {
        val phone = FakeShaker()
        val shake = shake(phone)
        for ((large, small) in listOf(200 to 90, 10 to 255, 0 to 1, 0 to 0)) {
            shake.ask(large, small)
            now += 100
        }
        assertEquals(listOf(200, 127, 0), phone.calls)
        assertFalse(shake.shaking)
    }

    @Test
    fun it_is_renewed_before_it_ends_and_stopped_at_once() {
        val phone = FakeShaker()
        val shake = shake(phone)
        repeat(41) {
            shake.ask(80, 0)
            now += 50
        }
        // 0, 700 and 1400 ms, each for at most 1000.
        assertEquals(listOf(80, 80, 80), phone.calls)
        assertTrue(shake.shaking)
        shake.ask(0, 0)
        shake.ask(0, 0)
        assertEquals(listOf(80, 80, 80, 0), phone.calls)
    }

    @Test
    fun a_game_that_changes_it_all_the_time_does_not_flood_the_phone() {
        val phone = FakeShaker()
        val shake = shake(phone)
        repeat(100) {
            shake.ask(100 + it, 0)
            now += 8
        }
        assertEquals(20, phone.calls.size)
        // The last one is not forgotten: the PC says it again.
        now += 40
        shake.ask(199, 0)
        assertEquals(199, phone.calls.last())
    }

    @Test
    fun a_phone_without_strengths_shakes_from_40() {
        val phone = FakeShaker(scales = false)
        val shake = shake(phone)
        for (strength in listOf(39, 40, 255, 39)) {
            shake.ask(strength, 0)
            now += 100
        }
        assertEquals(listOf(255, 0), phone.calls)
    }

    @Test
    fun switched_off_it_stops() {
        val phone = FakeShaker()
        val shake = shake(phone)
        shake.ask(90, 0)
        shake.on = false
        shake.ask(90, 0)
        shake.ask(90, 0)
        assertEquals(listOf(90, 0), phone.calls)
    }
}

/** Made-up readings of a phone that lies in two hands, its long side level. */
class PadAimTest {
    private val aim = PadAim()
    private fun rad(degrees: Float) = degrees / 57.29578f

    /**
     * The phone turned [right] and tilted [up], degrees a second, held so [steep] (0 lying, 90
     * upright), in the axes of its screen: a turn to the right is one against the upright line.
     */
    private fun turned(right: Float, up: Float, steep: Double = 50.0, feel: Float = 1f) {
        val s = sin(Math.toRadians(steep)).toFloat()
        val c = cos(Math.toRadians(steep)).toFloat()
        val rates = floatArrayOf(rad(up), -rad(right) * s, -rad(right) * c)
        aim.turned(rates, floatArrayOf(0f, 9.81f * s, 9.81f * c), feel)
    }

    @Test
    fun a_still_hand_does_nothing() {
        turned(1.4f, 0f)
        assertEquals(0f to 0f, aim.x to aim.y)
        turned(0f, 0f)
        assertEquals(0f to 0f, aim.x to aim.y)
        aim.turned(floatArrayOf(1f, 1f, 1f), floatArrayOf(0f, 0f, 0f), 1f)
        assertEquals(0f to 0f, aim.x to aim.y)
    }

    @Test
    fun from_24_percent_evenly_to_a_full_push_at_120_degrees() {
        assertEquals(0f, PadAim.push(1.49f, 1f))
        assertEquals(0.24f, PadAim.push(1.5f, 1f), 0.001f)
        assertEquals(0.62f, PadAim.push(60.75f, 1f), 0.001f)
        assertEquals(1f, PadAim.push(120f, 1f), 0.001f)
        assertEquals(1f, PadAim.push(900f, 1f), 0.001f)
        // The feel of the stick makes it quicker or calmer.
        assertEquals(0.43f, PadAim.push(60.75f, 0.5f), 0.001f)
        assertEquals(0.81f, PadAim.push(60.75f, 1.5f), 0.001f)
    }

    @Test
    fun right_is_right_and_up_is_up_however_steeply_it_is_held() {
        for (steep in listOf(0.0, 20.0, 50.0, 90.0, 120.0)) {
            turned(120f, 0f, steep)
            assertEquals("$steep", 1f, aim.x, 0.001f)
            assertEquals("$steep", 0f, aim.y, 0.001f)
            turned(-60.75f, 0f, steep)
            assertEquals("$steep", -0.62f, aim.x, 0.001f)
            // As a thumb pushes it: away is less.
            turned(0f, 120f, steep)
            assertEquals("$steep", -1f, aim.y, 0.001f)
            assertEquals("$steep", 0f, aim.x, 0.001f)
            turned(0f, -60.75f, steep)
            assertEquals("$steep", 0.62f, aim.y, 0.001f)
        }
        turned(200f, 200f)
        assertEquals(1f, hypot(aim.x, aim.y), 0.001f)
        assertEquals(-aim.x, aim.y, 0.001f)
        aim.rest()
        assertEquals(0f to 0f, aim.x to aim.y)
    }

    /** The same movement of the hands, read by the phone's own axes in both ways of lying down. */
    @Test
    fun it_is_the_same_whichever_side_is_up() {
        val s = sin(Math.toRadians(50.0)).toFloat()
        val c = cos(Math.toRadians(50.0)).toFloat()
        // On the screen: turned to the right, 60.75 degrees a second.
        val rates = floatArrayOf(0f, -rad(60.75f) * s, -rad(60.75f) * c)
        val gravity = floatArrayOf(0f, 9.81f * s, 9.81f * c)
        // From the screen's axes back to the phone's.
        fun left(v: FloatArray) = floatArrayOf(v[1], -v[0], v[2])
        fun right(v: FloatArray) = floatArrayOf(-v[1], v[0], v[2])
        for ((rotation, phone) in listOf(Surface.ROTATION_90 to ::left, Surface.ROTATION_270 to ::right)) {
            aim.turned(
                AndroidMotion.onScreen(phone(rates), rotation), AndroidMotion.onScreen(phone(gravity), rotation), 1f,
            )
            assertEquals(0.62f, aim.x, 0.001f)
            assertEquals(0f, aim.y, 0.001f)
        }
    }
}
