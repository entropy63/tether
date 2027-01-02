package app.tether.phone

import app.tether.phone.camera.Mic
import app.tether.phone.camera.Microphone
import app.tether.phone.camera.SoundTimes
import app.tether.phone.camera.Stamps
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.nio.ByteBuffer
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.math.abs

/** The sound of recordings on this side, with a pretend microphone and encoder. */
@RunWith(RobolectricTestRunner::class)
class MicrophoneTest {
    private val ears = FakeEars()
    private val said = CopyOnWriteArrayList<String>()
    private val times = CopyOnWriteArrayList<Long>()
    private var mic: Microphone? = null

    private fun listen() = ears.listen(object : Microphone.Events {
        override fun sound(data: ByteBuffer, size: Int, time: Long) {
            assertEquals(340, size)
            times.add(time)
        }

        override fun hears(on: Boolean, why: String) {
            said.add(if (on) "sound" else why)
        }
    }).also { mic = it }

    @After
    fun end() {
        mic?.stop()
        until("nothing is left open") { ears.open == 0 }
    }

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 10_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what, $said" }
            Thread.sleep(2)
        }
    }

    private fun more() {
        val now = times.size
        until("more sound") { times.size > now + 3 }
    }

    @Test
    fun it_listens_until_it_is_stopped() {
        listen()
        more()
        assertEquals(listOf("sound"), said)
        assertTrue(times.zipWithNext().all { (a, b) -> b > a })
        mic!!.stop()
        until("let go") { ears.open == 0 }
        val had = times.size
        Thread.sleep(50)
        assertEquals("nothing more", had, times.size)
        assertEquals(listOf(1, 1), listOf(ears.mics.size, ears.coders.size))
        assertEquals("a stop is no fault", listOf("sound"), said)
    }

    @Test
    fun not_allowed_is_said_once_and_tried_again() {
        ears.refused = true
        listen()
        until("several tries") { ears.coders.size > 3 }
        assertEquals(listOf("SecurityException"), said)
        assertEquals(0, ears.mics.size)
        ears.refused = false
        more()
        assertEquals(listOf("SecurityException", "sound"), said)
    }

    @Test
    fun a_microphone_or_an_encoder_that_dies_comes_back() {
        for (die in listOf({ ears.mics.last().dead = true }, { ears.coders.last().dead = true }, { ears.noCoder = true; ears.mics.last().dead = true })) {
            said.clear()
            mic?.stop()
            listen()
            more()
            die()
            until("said") { said.size >= 2 }
            assertEquals("IllegalStateException", said[1])
            ears.noCoder = false
            more()
            assertEquals(listOf("sound", "IllegalStateException", "sound"), said)
            until("only one is open") { ears.open == 2 }
        }
    }

    @Test
    fun during_a_call_there_is_none_and_afterwards_there_is() {
        listen()
        more()
        ears.mics.last().muted = true
        until("said") { said.size == 2 }
        val had = times.size
        Thread.sleep(50)
        assertTrue("no silence is sent for it", times.size <= had + 1)
        ears.mics.last().muted = false
        more()
        assertEquals(listOf("sound", "muted", "sound"), said)
        assertEquals("the same one goes on", 1, ears.mics.size)
    }

    // When it was.

    private val piece = 1024 * 1_000_000_000L / 48_000

    @Test
    fun one_piece_follows_on_the_other_though_what_android_says_jumps_about() {
        val times = SoundTimes()
        val begun = 7_000_000_000L
        // 0.02 % too quick, as two clocks are.
        fun at(sample: Long) = begun + sample * 1_000_000_000 / 48_000 * 9_998 / 10_000
        var before = 0L
        for (i in 0L until 50_000) {
            val first = i * 1024
            val jitter = (i * 7919 % 9 - 4) * 1_000_000
            val heard = Mic.Heard(first + 1024, at(first + 1024) + jitter)
            val time = times.of(first, heard, at(first + 1024) + 30_000_000)
            assertTrue("$i", abs(time * 1_000 - at(first)) < 8_000_000)
            if (i > 0) assertTrue("$i: ${time - before}", time - before in 20_500..22_200)
            before = time
        }
    }

    @Test
    fun a_gap_is_a_gap_and_nonsense_is_passed_over() {
        val times = SoundTimes()
        val now = 7_000_000_000L
        assertEquals("nothing said: it was just now", (now - piece) / 1_000, times.of(0, null, now))
        // Half a second was lost: told by the later time.
        val late = now + piece + 500_000_000
        assertEquals((late - piece) / 1_000, times.of(1024, null, late))
        // By another clock, or of tomorrow.
        for ((i, odd) in listOf(5L, late * 9).withIndex()) {
            val time = times.of(2048L + i * 1024, Mic.Heard(0, odd), late + piece * (i + 1))
            assertEquals(((late + piece * i) / 1_000).toDouble(), time.toDouble(), 2.0)
        }
    }

    /** What a clap is for the person: both through their own delays, and with any clock that a camera may have. */
    @Test
    fun a_flash_and_a_beep_at_the_same_moment_have_the_same_time() {
        val clap = 20_000_000_000L
        for (slept in listOf(0L, 300_000_000L, 9_000_000_000_000L)) {
            for (counts in listOf(0L, slept)) {
                val stamps = Stamps()
                var flash = 0L
                for (i in -60L..0L) {
                    val taken = clap + i * 33_333_333
                    val now = taken + 70_000_000 + i % 3 * 5_000_000
                    flash = stamps.of(taken + counts, now, now + slept) / 1_000
                }
                val times = SoundTimes()
                var beep = 0L
                for (i in -90L..0L) {
                    val first = (i + 90) * 1024
                    // Android knows of the newest it has, and the thread comes to it later.
                    val whole = clap + (i + 1) * piece
                    beep = times.of(first, Mic.Heard(first + 1024, whole).takeIf { i > -85 }, whole + 25_000_000)
                }
                assertTrue("$slept $counts: ${beep - flash}", abs(beep - flash) < 10_000)
            }
        }
    }
}
