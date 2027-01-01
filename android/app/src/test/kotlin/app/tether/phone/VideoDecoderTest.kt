package app.tether.phone

import android.graphics.SurfaceTexture
import android.os.Looper
import android.view.Surface
import app.tether.phone.screen.Codec
import app.tether.phone.screen.Codecs
import app.tether.phone.screen.PictureSink
import app.tether.phone.screen.VideoDecoder
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowLog
import java.time.Duration

/** What a tablet's decoder may do: not start, stop with an error, or take pictures and show none. */
@RunWith(RobolectricTestRunner::class)
class VideoDecoderTest {
    private enum class Does { Draw, Nothing, NotStart, Fail }

    /** Decoders of which the first does the first of [does], and so on; the last one stands for all that follow. */
    private class Fakes(vararg val does: Does) : Codecs {
        val opened = mutableListOf<Boolean>()
        var running = 0
        lateinit var heard: Codecs.Heard

        override fun open(careful: Boolean, width: Int, height: Int, on: Surface, heard: Codecs.Heard): Codec {
            val now = does[minOf(opened.size, does.lastIndex)]
            opened += careful
            this.heard = heard
            if (now == Does.NotStart) throw IllegalStateException("fake.avc did not start", IllegalArgumentException("size"))
            running++
            return object : Codec {
                override val name = "fake.avc"
                override fun give(index: Int, data: ByteArray, offset: Int, key: Boolean) = Unit
                override fun done(index: Int, draw: Boolean) = Unit
                override fun stop() { running-- }
            }.also {
                // As Android does it: later, from another call.
                android.os.Handler(Looper.getMainLooper()).post {
                    heard.room(0)
                    if (now == Does.Draw) heard.decoded(0, true)
                    if (now == Does.Fail) heard.error(IllegalStateException("broke"))
                }
            }
        }
    }

    private class Watcher : PictureSink.Viewer {
        var keys = 0
        var given = false
        override var watching = true
        override fun needsKey() { keys++ }
        override fun cannotShow() {
            given = true
            watching = false
        }
    }

    private val looper = shadowOf(Looper.getMainLooper())
    private fun pass(ms: Long) = looper.idleFor(Duration.ofMillis(ms))
    private fun surface() = Surface(SurfaceTexture(0))
    private val picture = ByteArray(9)
    private fun log() = ShadowLog.getLogsForTag("TetherScreen").map { it.msg }

    private fun decoder(codecs: Codecs, watcher: Watcher, on: Surface? = surface()) = VideoDecoder(codecs).apply {
        begin(watcher)
        sizes(1280, 720)
        show(on)
    }

    /** The PC answers each wish for a key picture, for [seconds]. */
    private fun play(decoder: VideoDecoder, watcher: Watcher, seconds: Int) {
        var had = -1
        repeat(seconds * 4) {
            if (watcher.watching && watcher.keys != had) {
                had = watcher.keys
                decoder.picture(picture, 1, true)
            }
            pass(250)
        }
    }

    @Test
    fun one_that_draws_is_left_alone() {
        val (codecs, watcher) = Fakes(Does.Draw) to Watcher()
        play(decoder(codecs, watcher), watcher, 30)
        assertEquals(listOf(false), codecs.opened)
        assertEquals(0, watcher.keys)
        assertFalse(watcher.given)
        assertTrue(log().any { it.startsWith("fake.avc draws, after") })
    }

    @Test
    fun one_that_does_not_start_is_tried_again_then_the_careful_one_then_it_is_said() {
        val (codecs, watcher) = Fakes(Does.NotStart) to Watcher()
        play(decoder(codecs, watcher), watcher, 2)
        assertEquals(listOf(false, false, true), codecs.opened)
        assertTrue(watcher.given)
        assertTrue(log().toString(), log().last().startsWith("given up: decoder, 1280x720, failure 3: no start: IllegalStateException"))
        assertTrue(log().last().contains("size"))
    }

    @Test
    fun one_that_shows_nothing_for_8_seconds_counts_as_failed() {
        val (codecs, watcher) = Fakes(Does.Nothing) to Watcher()
        val decoder = decoder(codecs, watcher)
        play(decoder, watcher, 7)
        assertEquals(listOf(false), codecs.opened)
        play(decoder, watcher, 30)
        assertEquals(listOf(false, false, true), codecs.opened)
        assertTrue(watcher.given)
        assertEquals(0, codecs.running)
        assertTrue(log().toString(), log().any { "nothing drawn in 8 s" in it })
    }

    @Test
    fun one_that_breaks_gets_the_careful_one_which_is_kept_for_the_next_viewing() {
        val codecs = Fakes(Does.Fail, Does.Fail, Does.Draw)
        val watcher = Watcher()
        val decoder = decoder(codecs, watcher)
        play(decoder, watcher, 30)
        assertEquals(listOf(false, false, true), codecs.opened)
        assertFalse(watcher.given)
        // Full screen: another surface, and another viewing.
        val next = Watcher()
        decoder.begin(next)
        decoder.show(surface())
        play(decoder, next, 3)
        assertEquals(listOf(false, false, true, true), codecs.opened)
    }

    @Test
    fun after_it_was_said_a_new_try_begins_from_the_start() {
        val codecs = Fakes(Does.NotStart, Does.NotStart, Does.NotStart, Does.Draw)
        val first = Watcher()
        val decoder = decoder(codecs, first)
        play(decoder, first, 2)
        assertTrue(first.given)
        val next = Watcher()
        decoder.begin(next)
        play(decoder, next, 10)
        assertEquals(listOf(false, false, true, false), codecs.opened)
        assertFalse(next.given)
    }

    @Test
    fun pictures_with_nowhere_to_draw_are_said_too() {
        val (codecs, watcher) = Fakes(Does.Draw) to Watcher()
        val decoder = decoder(codecs, watcher, on = null)
        assertTrue(decoder.picture(picture, 1, true))
        pass(7_900)
        assertFalse(watcher.given)
        pass(200)
        assertTrue(watcher.given)
        assertEquals(listOf("given up: there was nowhere to draw for 8 s"), log())
    }

    @Test
    fun a_viewing_that_ended_says_nothing_any_more() {
        val (codecs, watcher) = Fakes(Does.Nothing) to Watcher()
        val decoder = decoder(codecs, watcher)
        decoder.picture(picture, 1, true)
        watcher.watching = false
        pass(20_000)
        assertEquals(0, watcher.keys)
        assertFalse(watcher.given)
    }
}
