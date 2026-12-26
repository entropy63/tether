package app.tether.phone

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorManager
import android.view.Surface
import app.tether.phone.input.AirClick
import app.tether.phone.input.AirMouse
import app.tether.phone.input.AirMove
import app.tether.phone.input.AirPrefs
import app.tether.phone.input.AirSettings
import app.tether.phone.input.AirTouch
import app.tether.phone.input.AndroidMotion
import app.tether.phone.input.Fingers
import app.tether.phone.input.InputEvent
import app.tether.phone.input.InputEvent.Button
import app.tether.phone.input.InputEvent.Click
import app.tether.phone.input.InputEvent.Move
import app.tether.phone.input.Motion
import app.tether.phone.input.MouseButton.Left
import app.tether.phone.input.MouseButton.Middle
import app.tether.phone.input.MouseButton.Right
import app.tether.phone.input.Touchpad
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.SensorBuilder
import org.robolectric.shadows.SensorEventBuilder
import kotlin.math.cos
import kotlin.math.sin

/** Sensors that a test turns by hand. */
class FakeMotion(override val there: Boolean = true) : Motion {
    var listener: ((FloatArray, FloatArray, Long) -> Unit)? = null
    /** Also after the end: a reading may be on its way still. */
    private var told: ((FloatArray, FloatArray, Long) -> Unit)? = null
    var starts = 0
    var screenTurns = 0
    var refuse = false
    private var nanos = 0L

    override fun start(turned: (rates: FloatArray, gravity: FloatArray, nanos: Long) -> Unit): Boolean {
        check(listener == null) { "started twice" }
        starts++
        if (!refuse) listener = turned
        told = turned
        return !refuse
    }

    override fun screenTurned() {
        screenTurns++
    }

    override fun stop() {
        listener = null
    }

    val listening get() = listener != null

    /** [millis] of turning to the right, about 35 degrees a second. */
    fun turn(millis: Long = 100) = repeat((millis / 20).toInt()) {
        say(floatArrayOf(0f, 0f, -0.6f), floatArrayOf(0f, 0f, 9.81f))
    }

    /** Tilted up without being rolled, its top now this many degrees up; 20 ms of it. */
    fun tilt(degrees: Double) = (degrees * Math.PI / 180).let {
        say(floatArrayOf(0.6f, 0f, 0f), floatArrayOf(0f, (9.81 * sin(it)).toFloat(), (9.81 * cos(it)).toFloat()))
    }

    /** It lies on the table. */
    fun rest() = say(floatArrayOf(0f, 0f, 0f), floatArrayOf(0f, 0f, 9.81f))

    private fun say(rates: FloatArray, gravity: FloatArray) {
        nanos += 20_000_000
        told?.invoke(rates, gravity, nanos)
    }
}

/** Taps, holds and what beside them moves. The circle is around 100, 100 and 50 wide to each side. */
class AirMouseTest {
    private val motion = FakeMotion()
    private val sent = mutableListOf<InputEvent>()
    private var now = 1_000L
    private val later = mutableListOf<Pair<Long, () -> Unit>>()
    private val air = AirMouse(motion) { now }.apply {
        out = { sent += it }
        on = true
    }
    private val pad = Touchpad(
        out = {
            air.heard(it)
            sent += it
        },
        later = { millis, run ->
            val entry = now + millis to run
            later += entry
            ({ later -= entry })
        },
        middle = { true },
    )
    private val touch = AirTouch(air, pad) { x, y -> air.on && x in 50f..150f && y in 50f..150f }

    private fun due() = later.filter { it.first <= now }.forEach {
        later -= it
        it.second()
    }

    /** Time goes on, and the phone turns to the right all the while. */
    private fun turning(millis: Long) = repeat((millis / 20).toInt()) {
        now += 20
        due()
        motion.turn(20)
    }

    private fun down(id: Long, x: Float = 100f, y: Float = 100f) = touch.down(id, x, y, now)
    private fun up(id: Long) = touch.up(id, now)
    private val clicks get() = sent.filter { it !is Move }
    private val moves get() = sent.filterIsInstance<Move>()

    private fun choose(move: AirMove, click: AirClick = AirClick.Screen) {
        air.settings = AirSettings(move, click)
    }

    @Test
    fun nothing_listens_until_a_finger_holds_the_circle_and_nothing_after_it() {
        turning(100)
        assertEquals(0, motion.starts)
        down(1)
        assertTrue(motion.listening && air.moving.value)
        turning(400)
        assertTrue(moves.isNotEmpty() && moves.all { it.dx > 0 && it.dy == 0 })
        up(1)
        assertFalse(motion.listening || air.moving.value)
        assertTrue("held too long to be a tap", clicks.isEmpty())
        val before = sent.size
        turning(200)
        assertEquals(before, sent.size)
    }

    @Test
    fun the_first_60_ms_of_a_touch_move_nothing() {
        down(1)
        // Readings at 20 and at 40 ms, and one just before it is over.
        turning(40)
        now += 19
        motion.turn(20)
        assertTrue(sent.isEmpty())
        turning(200)
        assertTrue(moves.isNotEmpty())
        // No making up for what was left out.
        assertTrue("$moves", moves.sumOf { it.dx } < 4_200 * 0.6 * 0.2)
    }

    @Test
    fun a_tap_on_the_circle_is_a_left_click_and_nothing_moves_after_it() {
        down(1)
        turning(60)
        up(1)
        assertEquals(listOf<InputEvent>(Click(Left)), sent)
        turning(300)
        assertEquals(listOf<InputEvent>(Click(Left)), sent)
        down(1)
        now += 200
        up(1)
        assertEquals("200 ms are no tap", 1, clicks.size)
        down(1)
        touch.move(1, 107f, 100f, now)
        touch.move(1, 100f, 100f, now)
        up(1)
        assertEquals("it slid", 1, clicks.size)
    }

    @Test
    fun two_fingers_are_a_right_click_wherever_the_second_one_lands() {
        for (move in AirMove.entries) for (other in listOf(130f, 190f)) for (firstOn in listOf(true, false)) {
            choose(move)
            sent.clear()
            val (a, b) = if (firstOn) 100f to other else other to 100f
            down(1, a); now += 20
            down(2, b); now += 50
            up(1); now += 30
            up(2)
            turning(400)
            assertEquals("$move, $other, $firstOn", listOf<InputEvent>(Click(Right)), sent)
            assertFalse(motion.listening)
        }
    }

    @Test
    fun a_tap_with_two_fingers_moves_nothing_while_they_lift() {
        choose(AirMove.Hold)
        down(1); now += 10
        down(2, 130f)
        turning(60)
        sent.clear()
        up(1)
        turning(100)
        up(2)
        assertEquals(listOf<InputEvent>(Click(Right)), sent)
    }

    @Test
    fun the_pad_works_beside_a_finger_that_holds_the_circle() {
        down(1)
        turning(400)
        sent.clear()
        // A tap there is a click, and a drag moves.
        down(2, 200f, 40f)
        now += 60
        up(2)
        turning(300)
        assertEquals(listOf<InputEvent>(Click(Left)), clicks)
        assertTrue(motion.listening)
        sent.clear()
        down(2, 200f, 40f)
        for (i in 1..10) touch.move(2, 200f, 40f + i * 5, now + i * 10)
        assertTrue("$sent", moves.isNotEmpty() && moves.all { it.dy > 0 })
        touch.up(2, now + 110)
        assertTrue(motion.listening)
        up(1)
        assertFalse(motion.listening)
    }

    @Test
    fun a_second_finger_that_drags_at_once_is_the_pad_s_and_loses_nothing() {
        val alone = mutableListOf<InputEvent>()
        val plain = Touchpad({ alone += it }, { _, _ -> {} })
        fun drag(on: Fingers) {
            on.down(2, 200f, 40f, now + 20)
            for (i in 1..10) on.move(2, 200f, 40f + i * 5, now + 20 + i * 10)
            on.up(2, now + 130)
        }
        down(1)
        drag(touch)
        drag(plain)
        assertEquals(alone, sent)
    }

    /** Over the head of someone who lies in bed. */
    private fun tilting(from: Int, to: Int): List<Move> {
        sent.clear()
        for (degrees in from..to) {
            now += 20
            due()
            motion.tilt(degrees.toDouble())
        }
        return moves
    }

    @Test
    fun a_tap_past_the_ceiling_does_not_turn_up_and_down_around() {
        choose(AirMove.Toggle)
        down(1); up(1)
        assertTrue(tilting(60, 145).all { it.dy < 0 })
        down(1, 200f); now += 50; up(1)
        val after = tilting(145, 175)
        assertTrue("$after", after.size > 5 && after.all { it.dy < 0 })
    }

    @Test
    fun a_screen_that_turned_is_begun_with_anew() {
        choose(AirMove.Toggle)
        down(1); up(1)
        tilting(60, 145)
        air.screenTurned()
        val after = tilting(145, 170)
        down(1); up(1)
        down(1); up(1)
        val fresh = tilting(145, 170)
        assertTrue("$after, $fresh", after.isNotEmpty() && fresh.isNotEmpty())
        assertEquals(fresh.first().dy > 0, after.last().dy > 0)
    }

    @Test
    fun toggle_starts_with_one_tap_and_stops_with_the_next() {
        choose(AirMove.Toggle)
        down(1)
        assertFalse("not before it lifts", motion.listening)
        now += 80
        up(1)
        assertTrue(motion.listening && air.moving.value)
        turning(500)
        assertTrue(moves.isNotEmpty())
        sent.clear()
        down(1)
        turning(300)
        assertTrue("a finger on the circle is about to stop it", sent.isEmpty())
        up(1)
        assertFalse(motion.listening || air.moving.value)
        assertTrue(sent.isEmpty())
        // Slid off the circle: no, thank you.
        down(1)
        touch.move(1, 170f, 100f, now)
        up(1)
        assertFalse(motion.listening)
    }

    /** The phone was put down. */
    private fun resting(millis: Long) = repeat((millis / 20).toInt()) {
        now += 20
        due()
        motion.rest()
    }

    @Test
    fun toggle_ends_by_itself_two_minutes_after_the_last_step() {
        choose(AirMove.Toggle)
        down(1); up(1)
        turning(500)
        resting(119_000)
        assertTrue("not yet", motion.listening && air.moving.value)
        // Taken up again: the two minutes begin anew.
        turning(500)
        resting(119_000)
        assertTrue("counted from the last step", motion.listening)
        sent.clear()
        resting(2_000)
        assertFalse(motion.listening || air.moving.value)
        assertTrue("nothing was held", sent.isEmpty())
        assertTrue("it is not switched off", air.on)
        down(1); up(1)
        resting(119_000)
        assertTrue("a tap starts it, and the two minutes", motion.listening)
        turning(200)
        assertTrue(moves.isNotEmpty())
    }

    @Test
    fun toggle_ends_also_when_it_never_moved_or_something_lies_on_the_circle() {
        choose(AirMove.Toggle)
        down(1); up(1)
        resting(121_000)
        assertFalse(motion.listening)
        down(1); up(1)
        down(1)
        turning(121_000)
        assertFalse(motion.listening)
    }

    @Test
    fun hold_goes_on_for_as_long_as_the_finger_is_there() {
        down(1)
        resting(300_000)
        assertTrue(motion.listening && air.moving.value)
        up(1)
        assertFalse(motion.listening)
    }

    @Test
    fun beside_the_circle_a_tap_clicks_and_the_pointer_waits_for_it() {
        choose(AirMove.Toggle)
        down(1); up(1)
        turning(200)
        sent.clear()
        down(1, 200f)
        turning(40)
        assertTrue(sent.isEmpty())
        up(1)
        turning(160)
        assertTrue("$sent", sent.isEmpty())
        turning(100)
        assertEquals(Click(Left), sent.first())
        assertTrue("and goes on after it", moves.isNotEmpty() && motion.listening)
    }

    @Test
    fun a_drag_beside_the_circle_is_a_drag_with_two_taps_too() {
        choose(AirMove.Toggle)
        down(1, 200f); now += 50; up(1); now += 50
        down(1, 200f)
        for (i in 1..5) touch.move(1, 200f, 100f + i * 10, now + i * 10)
        touch.up(1, now + 60)
        assertEquals(listOf<InputEvent>(Button(Left, true), Button(Left, false)), clicks)
    }

    @Test
    fun with_the_volume_buttons_to_click_no_tap_on_the_circle_does() {
        for (move in AirMove.entries) {
            choose(move, AirClick.Volume)
            down(1); now += 50; up(1)
            turning(300)
            down(1); down(2, 200f); now += 50; up(1); up(2)
            turning(300)
            assertTrue("$move: $clicks", clicks.isEmpty())
            // Beside it the touchpad is as always.
            down(1, 200f); now += 50; up(1)
            turning(300)
            down(1, 200f); down(2, 230f); now += 50; up(1); up(2)
            turning(300)
            down(1, 200f); down(2, 230f); down(3, 260f); now += 50; up(1); up(2); up(3)
            turning(300)
            assertEquals("$move", listOf<InputEvent>(Click(Left), Click(Right), Click(Middle)), clicks)
            air.end()
            sent.clear()
        }
    }

    @Test
    fun whatever_ends_it_ends_the_sensor_and_lets_go() {
        val ends = listOf<Pair<String, () -> Unit>>(
            "the switch" to { air.on = false },
            "taken away" to { air.end() },
        )
        for (move in AirMove.entries) for ((name, end) in ends) {
            air.on = true
            choose(move)
            down(1)
            if (move == AirMove.Toggle) up(1)
            assertTrue(motion.listening)
            sent.clear()
            end()
            assertFalse("$move, $name", motion.listening || air.moving.value)
            assertTrue("$sent", Button(Left, false) in sent && Button(Right, false) in sent)
            sent.clear()
            // The finger is still there, and brings nothing back.
            turning(100)
            if (move == AirMove.Hold) up(1)
            assertTrue("$sent", sent.isEmpty())
            assertFalse(motion.listening)
        }
    }

    @Test
    fun fingers_taken_away_by_the_phone_stop_a_hold_and_click_nothing() {
        down(1)
        now += 50
        touch.cancel()
        assertFalse(motion.listening)
        assertTrue(sent.isEmpty())
        choose(AirMove.Toggle)
        down(1); up(1)
        down(1)
        touch.cancel()
        assertTrue("Toggle goes on", motion.listening)
        turning(200)
        assertTrue(moves.isNotEmpty())
    }

    @Test
    fun another_way_of_moving_stops_it_and_another_speed_does_not() {
        choose(AirMove.Toggle)
        down(1); up(1)
        air.settings = air.settings.copy(speed = 200)
        assertTrue(motion.listening)
        air.settings = air.settings.copy(move = AirMove.Hold)
        assertFalse(motion.listening)
    }

    @Test
    fun the_speed_is_its_own() {
        fun far(speed: Int): Int {
            air.settings = AirSettings(speed = speed)
            sent.clear()
            down(1)
            turning(60)
            turning(400)
            up(1)
            return moves.sumOf { it.dx }
        }
        val usual = far(100)
        assertEquals(usual / 2.0, far(50).toDouble(), 2.0)
        assertEquals(usual * 4.0, far(400).toDouble(), 4.0)
    }

    @Test
    fun a_phone_that_refuses_its_sensor_does_not_say_it_moves() {
        motion.refuse = true
        down(1)
        assertFalse(air.moving.value)
        up(1)
    }

    @Test
    fun while_off_every_finger_is_the_pad_s() {
        air.on = false
        down(1)
        for (i in 1..5) touch.move(1, 100f + i * 10, 100f, now + i * 10)
        touch.up(1, now + 60)
        assertTrue(moves.isNotEmpty())
        assertEquals(0, motion.starts)
    }

    @Test
    fun the_screen_s_direction_counts_in_toggle_and_not_under_a_holding_finger() {
        down(1)
        air.screenTurned()
        assertEquals(0, motion.screenTurns)
        up(1)
        air.screenTurned()
        assertEquals("nothing runs", 0, motion.screenTurns)
        choose(AirMove.Toggle)
        down(1); up(1)
        air.screenTurned()
        assertEquals(1, motion.screenTurns)
        assertTrue("and it goes on", motion.listening)
    }
}

/** The phone's own sensors, and what is stored. */
@RunWith(RobolectricTestRunner::class)
class AirPhoneTest {
    private val app get() = RuntimeEnvironment.getApplication()
    private val sensors get() = shadowOf(app.getSystemService(SensorManager::class.java))
    private fun sensor(type: Int): Sensor = SensorBuilder.newBuilder().setType(type).build().also { sensors.addSensor(it) }

    @Test
    fun a_phone_without_a_gyroscope_has_no_air_mouse() {
        assertFalse(AndroidMotion(app) { 0 }.there)
        sensor(Sensor.TYPE_ACCELEROMETER)
        assertFalse(AndroidMotion(app) { 0 }.there)
        sensor(Sensor.TYPE_GYROSCOPE)
        assertTrue(AndroidMotion(app) { 0 }.there)
    }

    @Test
    fun the_sensors_are_listened_to_from_start_to_stop() {
        val gyroscope = sensor(Sensor.TYPE_GYROSCOPE)
        val gravity = sensor(Sensor.TYPE_GRAVITY)
        var rotation = Surface.ROTATION_90
        val motion = AndroidMotion(app) { rotation }
        assertTrue(sensors.listeners.isEmpty())
        val told = mutableListOf<List<Float>>()
        assertTrue(motion.start { rates, down, _ -> told += (rates + down).toList() })
        assertEquals(1, sensors.listeners.size)
        fun send(from: Sensor, vararg values: Float) = sensors.sendSensorEventToListeners(
            SensorEventBuilder.newBuilder(from, values).setTimestamp(5).build(),
        )
        send(gyroscope, 1f, 2f, 3f)
        assertTrue("not before it is known where down is", told.isEmpty())
        // Lying down, the right side of the phone is the top of its screen.
        send(gravity, 9.81f, 0f, 0f)
        send(gyroscope, 1f, 2f, 3f)
        assertEquals(listOf(-2f, 1f, 3f, 0f, 9.81f, 0f), told.single().map { it + 0f })
        rotation = Surface.ROTATION_270
        motion.screenTurned()
        send(gyroscope, 1f, 2f, 3f)
        assertEquals(listOf(2f, -1f, 3f), told.last().take(3))
        motion.stop()
        assertTrue(sensors.listeners.isEmpty())
        send(gyroscope, 1f, 2f, 3f)
        assertEquals(2, told.size)
    }

    @Test
    fun a_sensor_that_refuses_leaves_nothing_listening() {
        sensor(Sensor.TYPE_GYROSCOPE)
        sensor(Sensor.TYPE_GRAVITY)
        sensors.setForceListenersToFail(true)
        assertFalse(AndroidMotion(app) { 0 }.start { _, _, _ -> })
        assertTrue(sensors.listeners.isEmpty())
    }

    @Test
    fun every_direction_of_the_screen_has_its_axes() {
        val of = floatArrayOf(1f, 2f, 3f)
        fun at(rotation: Int) = AndroidMotion.onScreen(of, rotation)
        assertArrayEquals(floatArrayOf(1f, 2f, 3f), at(Surface.ROTATION_0), 0f)
        assertArrayEquals(floatArrayOf(-2f, 1f, 3f), at(Surface.ROTATION_90), 0f)
        assertArrayEquals(floatArrayOf(-1f, -2f, 3f), at(Surface.ROTATION_180), 0f)
        assertArrayEquals(floatArrayOf(2f, -1f, 3f), at(Surface.ROTATION_270), 0f)
    }

    @Test
    fun the_choices_are_kept_and_nonsense_is_not() {
        assertEquals(AirSettings(AirMove.Hold, AirClick.Screen, 100), AirPrefs(app).read())
        val mine = AirSettings(AirMove.Toggle, AirClick.Volume, 230)
        AirPrefs(app).save(mine)
        assertEquals(mine, AirPrefs(app).read())
        val raw = app.getSharedPreferences("air_mouse", Context.MODE_PRIVATE)
        raw.edit().putString("move", "?").putInt("click", 3).putInt("speed", 9_000).commit()
        assertEquals(AirSettings(speed = 400), AirPrefs(app).read())
        raw.edit().putString("speed", "fast").commit()
        assertEquals(AirSettings(), AirPrefs(app).read())
    }
}
