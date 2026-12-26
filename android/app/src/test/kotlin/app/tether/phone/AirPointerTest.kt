package app.tether.phone

import app.tether.phone.input.AirPointer
import app.tether.phone.input.InputEvent.Move
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.sin
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private const val DEGREE = PI / 180

/** How the phone is held: which way its top points, how high, and how it is rolled around that. In degrees. */
private data class Held(val left: Double = 0.0, val up: Double = 0.0, val roll: Double = 0.0)

/** What the two sensors say of a phone that is held like [at] over [seconds]. */
private class Recording(val seconds: Double, val hertz: Int = 50, val at: (Double) -> Held) {
    /** The phone's own axes in the room, one a row: x to its right, y to its top, z out of its screen. */
    private fun axes(t: Double): Array<DoubleArray> {
        val held = at(t)
        val (l, u, r) = Triple(held.left * DEGREE, held.up * DEGREE, held.roll * DEGREE)
        fun room(x: Double, y: Double, z: Double): DoubleArray {
            // Rolled around its long side, then tilted up, then turned to the left.
            val (x1, z1) = x * cos(r) + z * sin(r) to -x * sin(r) + z * cos(r)
            val (y2, z2) = y * cos(u) - z1 * sin(u) to y * sin(u) + z1 * cos(u)
            return doubleArrayOf(x1 * cos(l) - y2 * sin(l), x1 * sin(l) + y2 * cos(l), z2)
        }
        return arrayOf(room(1.0, 0.0, 0.0), room(0.0, 1.0, 0.0), room(0.0, 0.0, 1.0))
    }

    private fun dot(a: DoubleArray, b: DoubleArray) = a[0] * b[0] + a[1] * b[1] + a[2] * b[2]

    fun rates(t: Double): FloatArray {
        val step = 1e-5
        val (before, after) = axes(t - step) to axes(t + step)
        val now = axes(t)
        val change = Array(3) { i -> DoubleArray(3) { (after[i][it] - before[i][it]) / (2 * step) } }
        return floatArrayOf(
            dot(change[1], now[2]).toFloat(), dot(change[2], now[0]).toFloat(), dot(change[0], now[1]).toFloat(),
        )
    }

    fun gravity(t: Double) = axes(t).map { (it[2] * 9.81).toFloat() }.toFloatArray()

    /** Where the pointer was after each reading. */
    fun path(pointer: AirPointer = AirPointer { 1f }): List<Pair<Int, Int>> {
        var x = 0
        var y = 0
        return (0..(seconds * hertz).toInt()).map { i ->
            val t = i / hertz.toDouble()
            pointer.move(rates(t), gravity(t), 5_000_000_000 + (t * 1e9).toLong())?.let {
                x += it.dx
                y += it.dy
            }
            x to y
        }
    }

    fun end(pointer: AirPointer = AirPointer { 1f }) = path(pointer).last()
}

/** From 0 to 1 in [seconds], as a hand does it: without a jerk at either end. */
private fun hand(t: Double, seconds: Double): Double {
    val part = (t / seconds).coerceIn(0.0, 1.0)
    return part * part * part * (10 - 15 * part + 6 * part * part)
}

private fun steady(t: Double, seconds: Double) = (t / seconds).coerceIn(0.0, 1.0)

private fun near(wanted: Double, got: Int, within: Double = 0.05) =
    assertTrue("$got for $wanted", abs(got - wanted) <= wanted * within)

class AirPointerTest {
    @Test
    fun a_phone_at_rest_moves_nothing_for_all_its_drift_and_the_hand_s_tremble() {
        val still = floatArrayOf(1f, 3f, 9.2f)
        for (hertz in listOf(50, 100, 200)) {
            val pointer = AirPointer { 4f }
            for (i in 0..10 * hertz) {
                val t = i / hertz.toDouble()
                val rates = floatArrayOf(
                    (0.012 + 0.05 * sin(2 * PI * 9 * t)).toFloat(),
                    (-0.010 + 0.05 * cos(2 * PI * 8 * t + 1)).toFloat(),
                    (0.012 + 0.05 * sin(2 * PI * 10 * t + 2)).toFloat(),
                )
                assertNull("$hertz a second, after $t s", pointer.move(rates, still, (t * 1e9).toLong()))
            }
        }
    }

    @Test
    fun thirty_degrees_cross_a_wide_screen() {
        for (turn in listOf<(Double, Double) -> Double>(::hand, ::steady)) for (hertz in listOf(50, 100, 200)) {
            val right = Recording(1.5, hertz) { Held(left = -30 * turn(it, 1.0)) }.end()
            near(1920.0, right.first)
            assertEquals(0, right.second)
            val up = Recording(1.5, hertz) { Held(up = 30 * turn(it, 1.0)) }.end()
            near(1920.0, -up.second)
            assertEquals(0, up.first)
        }
    }

    @Test
    fun left_right_up_and_down_are_what_they_say() {
        fun end(left: Double, up: Double) = Recording(1.0) { hand(it, 0.8).let { p -> Held(left * p, 20 + up * p, 25.0) } }.end()
        assertTrue(end(20.0, 0.0).let { (x, y) -> x < -900 && abs(y) <= 1 })
        assertTrue(end(-20.0, 0.0).let { (x, y) -> x > 900 && abs(y) <= 1 })
        assertTrue(end(0.0, 20.0).let { (x, y) -> y < -900 && abs(x) <= 1 })
        assertTrue(end(0.0, -20.0).let { (x, y) -> y > 900 && abs(x) <= 1 })
    }

    /** Right, up, and both at once back to where it was. */
    private fun round(t: Double, up: Double = 0.0, roll: Double = 0.0): Held {
        val back = hand(t - 1.6, 0.8)
        return Held(-25 * hand(t, 0.8) + 25 * back, up + 15 * hand(t - 0.8, 0.8) - 15 * back, roll)
    }

    @Test
    fun the_same_turn_gives_the_same_path_however_the_phone_is_rolled() {
        for (up in listOf(0.0, 20.0, -20.0)) {
            val flat = Recording(2.6) { round(it, up) }.path()
            assertTrue(flat.maxOf { it.first } > 1_200 && flat.minOf { it.second } < -700)
            for (roll in listOf(45.0, 90.0, 180.0, -90.0, 130.0)) {
                Recording(2.6) { round(it, up, roll) }.path().zip(flat).forEachIndexed { i, (now, before) ->
                    val apart = maxOf(abs(now.first - before.first), abs(now.second - before.second))
                    assertTrue("rolled $roll, $up up, reading $i: $now for $before", apart <= 1)
                }
            }
        }
    }

    @Test
    fun rolling_it_while_it_turns_changes_nothing_either() {
        val straight = Recording(1.2) { Held(left = -30 * hand(it, 1.0)) }.end()
        val rolled = Recording(1.2) { Held(left = -30 * hand(it, 1.0), roll = 170 * hand(it, 1.0)) }.end()
        near(straight.first.toDouble(), rolled.first, 0.03)
        assertTrue("$rolled", abs(rolled.second) < 60)
    }

    /** Held up in front of the face its top points at the ceiling, and it is the back that points at the PC. */
    @Test
    fun a_phone_that_stands_upright_works_the_same() {
        for (up in listOf(60.0, 75.0, 90.0)) {
            val right = Recording(1.5) { Held(left = -30 * hand(it, 1.0), up = up) }.end()
            near(1920.0, right.first)
            assertTrue("$right", abs(right.second) <= 1)
            val tilted = Recording(1.5) { Held(up = up - 15 + 30 * hand(it, 1.0)) }.end()
            near(1920.0, -tilted.second)
            assertTrue("$tilted", abs(tilted.first) <= 1)
        }
    }

    /** Over the head of someone who lies in bed: up stays up all the way past the ceiling. */
    @Test
    fun tilted_past_upright_the_pointer_does_not_turn_around() {
        val path = Recording(5.0) { Held(up = 30 + 130 * hand(it, 4.5)) }.path()
        path.zipWithNext().forEach { (before, now) -> assertTrue("$before, $now", now.second <= before.second) }
        assertTrue(path.last().second < -4_000)
    }

    /** Down to the floor or up to the ceiling and back again: it ends where it began, and up is up after it. */
    @Test
    fun tilted_far_and_back_up_is_still_up() {
        for ((far, rolls) in listOf(-80.0 to listOf(0.0, 90.0, 180.0, -90.0), 80.0 to listOf(0.0, 180.0))) for (roll in rolls) {
            val path = Recording(5.6) {
                Held(up = far * hand(it, 2.0) - far * hand(it - 2.2, 2.0) + 20 * hand(it - 4.4, 1.0), roll = roll)
            }.path()
            val (there, back) = path[105].second to path[215].second
            val name = "to $far, rolled $roll: $there, $back, ${path.last()}"
            assertTrue(name, if (far < 0) there > 4_000 else there < -4_000)
            assertTrue(name, abs(back) <= 20)
            assertTrue(name, path.last().second < back - 900)
        }
    }

    @Test
    fun wherever_it_starts_up_is_up() {
        val starts = listOf(-88.0, -80.0, -70.0, -60.0, -55.0, -50.0, 0.0, 50.0).flatMap { up ->
            listOf(0.0, 90.0, 180.0, -90.0).filter { up < 50 || it != 180.0 }.map { up to it }
        } + listOf(55.0, 70.0, 80.0, 100.0, 125.0).map { it to 0.0 }
        for ((start, roll) in starts) for (way in listOf(1, -1)) {
            if (start < -85 && way < 0) continue
            val end = Recording(1.2) { Held(up = start + way * 20 * hand(it, 1.0), roll = roll) }.end()
            assertTrue("from $start, rolled $roll, by ${20 * way}: $end", -end.second * way > 600)
        }
    }

    /** What a steady turn brings, of all that a turn as slow as that is to bring. */
    private fun arrives(degrees: Double, held: (Double) -> Held): Double {
        val end = Recording(4.0, 100, held).end()
        val all = degrees * DEGREE * 4 * AirPointer.PIXELS * AirPointer.gain((degrees * DEGREE).toFloat())
        return maxOf(abs(end.first), abs(end.second)) / all
    }

    @Test
    fun slow_aiming_gets_there() {
        for ((degrees, least) in listOf(3.0 to 0.5, 5.0 to 0.8)) {
            val turned = arrives(degrees) { Held(left = -degrees * it) }
            val tilted = arrives(degrees) { Held(up = degrees * it) }
            assertTrue("$degrees degrees a second: $turned, $tilted", turned >= least && tilted >= least)
        }
    }

    /** What a sensor says that is a little off. */
    @Test
    fun a_steady_error_of_the_sensor_moves_nothing() {
        for (axis in 0..2) for (way in listOf(-1, 1)) {
            val pointer = AirPointer { 4f }
            val rates = FloatArray(3) { if (it == axis) 0.015f * way else 0f }
            for (i in 0..3_000) assertNull(pointer.move(rates, floatArrayOf(1f, 3f, 9.2f), i * 10_000_000L))
        }
    }

    @Test
    fun lying_on_its_back_it_turns_too() {
        val turned = Recording(1.5) { Held(left = 30 * hand(it, 1.0)) }.end()
        near(1920.0, -turned.first)
    }

    @Test
    fun a_slow_start_has_no_step() {
        // Faster and faster, from nothing to 20 degrees a second.
        val path = Recording(8.0) { Held(left = -10 * it * it / 8) }.path()
        val steps = path.zipWithNext { before, now -> now.first - before.first }
        assertTrue("it moves", path.last().first > 2_000)
        assertTrue("first ${steps.first { it != 0 }}", steps.first { it != 0 } == 1)
        steps.zipWithNext().forEach { (before, now) -> assertTrue("$before, then $now", now - before in -1..2) }
    }

    @Test
    fun a_very_slow_turn_still_moves_it_by_single_pixels() {
        val path = Recording(4.0) { Held(left = -3 * it) }.path()
        val steps = path.drop(25).zipWithNext { before, now -> now.first - before.first }
        assertTrue("$steps", steps.all { it in 0..3 } && path.last().first > 100)
    }

    @Test
    fun quick_turns_go_further_than_slow_ones_and_evenly() {
        val ends = listOf(6.0, 4.0, 3.0, 2.0, 1.5, 1.0, 0.7, 0.5, 0.35, 0.25).map { seconds ->
            Recording(seconds + 0.5, 200) { Held(left = -30 * hand(it, seconds)) }.end().first
        }
        ends.zipWithNext().forEach { (slower, quicker) -> assertTrue("$ends", quicker > slower && quicker < slower * 1.45) }
    }

    @Test
    fun the_speed_is_a_factor_and_nothing_is_lost_in_rounding() {
        fun end(speed: Float) = Recording(2.6) { round(it) }.path(AirPointer { speed }).map { it.first }
        val (half, usual, most) = Triple(end(0.5f), end(1f), end(4f))
        for (i in most.indices) {
            assertTrue("${usual[i]} and ${most[i]}", abs(most[i] - 4 * usual[i]) <= 4)
            assertTrue("${half[i]} and ${most[i]}", abs(most[i] - 8 * half[i]) <= 8)
        }
    }

    private val level = floatArrayOf(0f, 0f, 9.81f)
    private val right = floatArrayOf(0f, 0f, -0.6f)

    /** What 20 ms of that turn are, in pixels, once it is under way. */
    private fun AirPointer.under(way: Long): Int {
        var last = 0
        for (t in 0..way step 20) last = move(right, level, t * 1_000_000)?.dx ?: 0
        return last
    }

    @Test
    fun a_gap_in_the_readings_is_not_a_jump() {
        val pointer = AirPointer { 1f }
        val usual = pointer.under(400)
        assertTrue("$usual", usual in 35..55)
        val after = pointer.move(right, level, 3_000L * 1_000_000)!!
        assertTrue("$after", after.dx <= usual * 2 + 2)
    }

    @Test
    fun wrong_times_and_wrong_numbers_do_nothing_and_it_goes_on_after_them() {
        val pointer = AirPointer { 1f }
        val usual = pointer.under(400)
        assertNull("twice the same", pointer.move(right, level, 400L * 1_000_000))
        assertNull("back in time", pointer.move(right, level, 100L * 1_000_000))
        assertEquals(usual.toDouble(), pointer.move(right, level, 120L * 1_000_000)!!.dx.toDouble(), 2.0)
        assertTrue(pointer.move(right, level, Long.MAX_VALUE / 2)!!.dx <= usual * 2 + 2)
        assertNull(pointer.move(right, level, 140L * 1_000_000))
        assertEquals(usual.toDouble(), pointer.move(right, level, 160L * 1_000_000)!!.dx.toDouble(), 2.0)
        assertNull(pointer.move(floatArrayOf(Float.NaN, 0f, 1f), level, 180L * 1_000_000))
        assertNull(pointer.move(right, floatArrayOf(0f, 0f, 0f), 200L * 1_000_000))
        assertNull(pointer.move(right, floatArrayOf(0f, Float.NaN, 0f), 220L * 1_000_000))
        // After readings that say nothing comes what comes after a gap.
        assertTrue(pointer.move(right, level, 240L * 1_000_000)!!.dx in usual..usual * 2 + 2)
        assertEquals(usual.toDouble(), pointer.move(right, level, 260L * 1_000_000)!!.dx.toDouble(), 2.0)
    }

    @Test
    fun it_sends_no_more_often_than_a_finger_would_and_says_how_long_it_took() {
        val pointer = AirPointer { 1f }
        // A phone whose sensor is faster than it was asked to be.
        val moves = (0..1_000L step 2).mapNotNull { pointer.move(right, level, it * 1_000_000) }
        assertTrue("${moves.size} in a second", moves.size in 100..126)
        assertEquals(1_000.0, moves.sumOf(Move::over).toDouble(), 20.0)
        assertTrue(moves.drop(1).all { it.over in 7..9 })
    }

    @Test
    fun starting_again_brings_nothing_of_the_last_time() {
        val pointer = AirPointer { 1f }
        pointer.under(400)
        pointer.reset()
        assertNull(pointer.move(floatArrayOf(0f, 0f, 0f), level, 900L * 1_000_000))
        assertNull(pointer.move(floatArrayOf(0f, 0f, 0f), level, 920L * 1_000_000))
    }
}
