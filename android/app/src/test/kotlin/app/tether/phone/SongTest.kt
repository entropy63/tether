package app.tether.phone

import android.graphics.Bitmap
import android.graphics.Color
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.Command
import app.tether.phone.link.LinkCode
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Mic
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.link.Song
import app.tether.phone.link.SongFeed
import app.tether.phone.link.SongNow
import app.tether.phone.link.SongPort
import app.tether.phone.link.SongUi
import app.tether.phone.link.coverOf
import app.tether.phone.ui.home.SongSmall
import app.tether.phone.ui.home.SongWide
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.home.minutes
import app.tether.phone.ui.home.rememberPcSong
import app.tether.phone.ui.theme.TetherTheme
import java.io.ByteArrayOutputStream
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.math.pow
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.GraphicsMode

/** A song as the PC tells it. */
internal val Ferry = Song(
    "Evening Ferry", "The Paper Boats", "Music", playing = true, positionMs = 84_000, lengthMs = 228_000,
    next = true, previous = true, picture = "ferry",
)
internal val Hills = Song("Clay Hills", "Orla and the Lanterns", "Browser", picture = "hills")

/** What Home knows of the PC's sound. */
internal fun soundOf(state: PcState = PcState(volume = 42, muted = false, mixer = true, mic = Mic(60, false), song = true)) =
    homeUi(LinkUi(Phase.Online, "My-PC", state = state, lastState = state))

private class FakePlayer : SongPort {
    val opened = CopyOnWriteArrayList<Long>()
    val cut = CopyOnWriteArrayList<Long>()
    val asked = CopyOnWriteArrayList<Pair<Long, Long>>()
    val pictures = CopyOnWriteArrayList<String>()
    val answers = LinkedBlockingQueue<Answer<SongNow?>>()
    /** A picture is on its way until this is let go. */
    val way = LinkedBlockingQueue<ByteArray>()
    @Volatile private var waiting: Long? = null

    override fun open(): Answer<Long> = Answer.Ok(opened.size + 1L).also { opened += it.value }
    override fun wait(handle: Long, secs: Int, seen: Long): Answer<SongNow?> {
        assertEquals(10, secs)
        waiting = handle
        asked += handle to seen
        val answer = answers.poll(20, TimeUnit.SECONDS) ?: Answer.Error(LinkCode.Unreachable)
        waiting = null
        return answer
    }
    override fun picture(handle: Long, id: String): ByteArray {
        pictures += id
        return way.poll(20, TimeUnit.SECONDS) ?: ByteArray(0)
    }
    override fun cut(handle: Long) {
        cut += handle
        if (waiting == handle) answers += Answer.Error(LinkCode.Unreachable)
    }
    fun tells(rev: Long, song: Song?) = answers.add(Answer.Ok(SongNow(rev, song)))
}

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class SongTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val pc = FakePlayer()
    private val some = ImageBitmap(1, 1)
    private fun feed(decode: (ByteArray) -> ImageBitmap? = { some }) =
        SongFeed(pc, { 500 }, pauses = longArrayOf(20), gapMs = 1, decode = decode).also { feeds += it }
    private val feeds = mutableListOf<SongFeed>()

    @After
    fun stop() = feeds.forEach { it.stop() }

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 10_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what" }
            Thread.sleep(5)
        }
    }

    @Test
    fun a_song_is_shown_at_once_and_its_picture_when_it_is_there() {
        val feed = feed()
        Thread.sleep(30)
        assertTrue(pc.opened.isEmpty())
        feed.start()
        pc.tells(7, Ferry)
        until("asked for the picture") { pc.pictures.size == 1 }
        assertEquals(SongUi(Ferry, 500), feed.ui.value)
        pc.way += ByteArray(3)
        until("the picture") { feed.ui.value?.picture == some }
        until("asked again") { pc.asked.size == 2 }
        assertEquals(listOf(1L to 0L, 1L to 7L), pc.asked.toList())
        // Another one, and back: that picture is still here.
        pc.tells(8, Hills)
        pc.way += ByteArray(3)
        until("the second") { feed.ui.value?.song == Hills && feed.ui.value?.picture != null }
        pc.tells(9, Ferry)
        until("back") { feed.ui.value?.song == Ferry && feed.ui.value?.picture != null }
        assertEquals(listOf("ferry", "hills"), pc.pictures.toList())
        // Nothing plays.
        pc.tells(10, null)
        until("nothing") { feed.ui.value == null }
    }

    @Test
    fun a_song_that_changes_under_its_picture_never_wears_it() {
        val feed = feed { if (it.size == 1) some else null }
        feed.start()
        pc.tells(1, Ferry)
        until("asked for the picture") { pc.pictures.size == 1 }
        // The PC plays something else by now and has no such picture.
        pc.tells(2, Hills)
        pc.way += ByteArray(0)
        until("the next") { pc.pictures.size == 2 }
        assertEquals(SongUi(Hills, 500), feed.ui.value)
        // A broken picture is none.
        pc.way += ByteArray(9)
        until("asked again") { pc.asked.size == 3 }
        assertEquals(SongUi(Hills, 500), feed.ui.value)
    }

    @Test
    fun leaving_home_ends_the_wait_and_forgets_the_song() {
        val feed = feed()
        feed.start()
        pc.tells(1, Hills.copy(picture = null))
        until("shown") { feed.ui.value != null && pc.asked.size == 2 }
        assertTrue(pc.pictures.isEmpty())
        feed.stop()
        until("cut") { 1L in pc.cut && feed.ui.value == null }
        Thread.sleep(60)
        assertEquals(1, pc.opened.size)
        assertEquals(2, pc.asked.size)
        feed.start()
        Thread.sleep(30)
        assertEquals("a stopped feed stays stopped", 1, pc.opened.size)
    }

    @Test
    fun one_lost_connection_keeps_the_song_and_a_second_does_not() {
        val feed = feed()
        feed.start()
        val song = Hills.copy(picture = null)
        pc.tells(5, song)
        until("shown") { pc.asked.size == 2 }
        pc.answers += Answer.Error(LinkCode.Unreachable)
        until("a new connection") { pc.asked.size == 3 }
        assertEquals(2L to 0L, pc.asked[2])
        assertEquals(song, feed.ui.value?.song)
        pc.answers += Answer.Error(LinkCode.Unreachable)
        until("forgotten") { feed.ui.value == null }
    }

    @Test
    fun it_is_asked_only_while_home_is_seen_and_the_pc_tells() {
        var on by mutableStateOf(false)
        var here by mutableStateOf(true)
        val made = mutableListOf<SongFeed>()
        compose.setContent { if (here) rememberPcSong(on) { feed().also { made += it } } }
        compose.waitForIdle()
        assertEquals("an older PC is never asked", 0, made.size)
        on = true
        compose.waitForIdle()
        until("asked") { pc.asked.size == 1 }
        compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        until("the app is left") { 1L in pc.cut }
        Thread.sleep(50)
        assertEquals(1, pc.asked.size)
        compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        compose.waitForIdle()
        until("asked again") { pc.asked.size == 2 }
        here = false
        compose.waitForIdle()
        until("another page") { 2L in pc.cut }
        assertEquals(2, made.size)
    }

    @Test
    fun the_cores_song_is_read() {
        val text = """{"ok":{"rev":18446744073709551605,"song":{"title":"Evening Ferry","artist":"The Paper Boats",
            "app":"Music","playing":true,"position_ms":84000,"length_ms":228000,"speed":100,"next":true,"previous":true,
            "picture":"ferry","newer":1}}}"""
        assertEquals(Answer.Ok(SongNow(-11, Ferry)), Answers.song(text))
        assertEquals(Answer.Ok(null), Answers.song("""{"ok":null}"""))
        assertEquals(Answer.Ok(SongNow(3, null)), Answers.song("""{"ok":{"rev":3,"song":null}}"""))
        assertEquals(
            Answer.Ok(SongNow(3, Song("Radio"))),
            Answers.song("""{"ok":{"rev":3,"song":{"title":"Radio","position_ms":null,"length_ms":null}}}"""),
        )
        assertEquals(Answer.Error(LinkCode.Protocol), Answers.song("""{"ok":{"rev":3,"song":{}}}"""))
        assertTrue((Answers.state("""{"ok":{"song":true}}""") as Answer.Ok).value.song)
        assertEquals(false, (Answers.state("""{"ok":{}}""") as Answer.Ok).value.song)
        assertEquals("""{"do":"previous_track"}""", Command.PreviousTrack.json())
        assertTrue("$Ferry ${SongUi(Ferry, 1)}".none { it == 'F' })
    }

    @Test
    fun time_is_counted_here() {
        assertEquals(85_500L, Ferry.after(1_500))
        assertEquals(87_000L, Ferry.copy(speed = 200).after(1_500))
        assertEquals(228_000L, Ferry.after(9_000_000))
        assertEquals(84_000L, Ferry.copy(playing = false).after(1_500))
        assertNull(Hills.after(1))
        assertEquals(listOf("0:00", "1:24", "59:59", "1:02:03"), listOf(999L, 84_000, 3_599_000, 3_723_000).map(::minutes))
    }

    @Test
    fun only_a_small_jpeg_is_a_picture() {
        fun coded(side: Int, format: Bitmap.CompressFormat) = ByteArrayOutputStream().also {
            Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888).compress(format, 80, it)
        }.toByteArray()
        val good = coded(640, Bitmap.CompressFormat.JPEG)
        assertEquals(640, coverOf(good)!!.width)
        assertNull(coverOf(coded(641, Bitmap.CompressFormat.JPEG)))
        assertNull(coverOf(coded(64, Bitmap.CompressFormat.PNG)))
        assertNull(coverOf("no picture".encodeToByteArray()))
        assertNull(coverOf(ByteArray(0)))
        assertNotNull(coverOf(resource("song/ferry.jpg")))
    }

    private fun resource(name: String) = javaClass.classLoader!!.getResourceAsStream(name)!!.readBytes()

    @Test
    fun every_key_says_what_it_does() {
        val done = mutableListOf<Any>()
        var home by mutableStateOf(soundOf())
        var ui by mutableStateOf(SongUi(Ferry, 0))
        compose.setContent {
            TetherTheme(dark = true) { SongWide(ui, home, { done += it }, { done += "apps" }, { 0 }) }
        }
        fun press(name: String) = compose.onNodeWithContentDescription(name).performClick()
        compose.onNodeWithText("Music").assertExists()
        compose.onNodeWithContentDescription("1:24 of 3:48").assertExists()
        listOf("Mute", "Previous track", "Pause", "Next track", "Mute the microphone").forEach(::press)
        compose.onNodeWithTag("mixer").performClick()
        assertEquals(
            listOf(
                Command.SetMuted(true), Command.PreviousTrack, Command.PlayPause, Command.NextTrack,
                Command.SetMicMuted(true), "apps",
            ),
            done.toList(),
        )
        compose.onNodeWithContentDescription("Pause").assertHeightIsAtLeast(48.dp)
        // A radio: no end, and no other track.
        ui = SongUi(Song("Night Radio", app = ""), 0)
        home = soundOf(PcState(volume = 42, muted = true, mic = Mic(60, true)))
        compose.onNodeWithTag("song-time").assertDoesNotExist()
        compose.onNodeWithText("Sound").assertExists()
        compose.onNodeWithTag("mixer").assertDoesNotExist()
        compose.onNodeWithContentDescription("Previous track").assertIsNotEnabled()
        compose.onNodeWithContentDescription("Next track").assertIsNotEnabled()
        compose.onNodeWithContentDescription("Play").assertIsEnabled()
        done.clear()
        listOf("Unmute", "Unmute the microphone").forEach(::press)
        assertEquals(listOf<Any>(Command.SetMuted(false), Command.SetMicMuted(false)), done.toList())
    }

    @Test
    fun the_time_runs_while_it_plays() {
        var now = 10_000L
        var ui by mutableStateOf(SongUi(Ferry, 10_000))
        compose.mainClock.autoAdvance = false
        compose.setContent { TetherTheme(dark = true) { SongWide(ui, soundOf(), {}, {}, { now }) } }
        compose.mainClock.advanceTimeBy(100)
        compose.onNodeWithContentDescription("1:24 of 3:48").assertExists()
        now += 2_000
        compose.mainClock.advanceTimeBy(2_000)
        compose.onNodeWithContentDescription("1:26 of 3:48").assertExists()
        ui = SongUi(Ferry.copy(playing = false, positionMs = 86_000), now)
        now += 5_000
        compose.mainClock.advanceTimeBy(5_000)
        compose.onNodeWithContentDescription("1:26 of 3:48").assertExists()
    }

    @Test
    fun keys_and_time_run_from_left_to_right_in_every_language() {
        compose.setContent {
            androidx.compose.runtime.CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) {
                TetherTheme(dark = true) { SongWide(SongUi(Ferry, 0), soundOf(), {}, {}, { 0 }) }
            }
        }
        fun left(name: String) = compose.onNodeWithContentDescription(name).getUnclippedBoundsInRoot().left
        assertTrue(left("Previous track") < left("Pause") && left("Pause") < left("Next track"))
    }

    /** WCAG: at least 4.5 to 1 for the white text, wherever it stands. */
    @Test
    fun white_text_is_read_even_on_a_white_picture() {
        val white = Bitmap.createBitmap(64, 64, Bitmap.Config.ARGB_8888).also { it.eraseColor(Color.WHITE) }.asImageBitmap()
        var wide by mutableStateOf(true)
        val ui = SongUi(Ferry, 0, white)
        compose.setContent {
            TetherTheme(dark = false) {
                Box(Modifier.width(300.dp)) {
                    if (wide) SongWide(ui, soundOf(), {}, {}, { 0 }) else SongSmall(ui, soundOf(), {}, {})
                }
            }
        }
        for (tag in listOf("song-wide", "song-small")) {
            wide = tag == "song-wide"
            compose.waitForIdle()
            val seen = compose.onNodeWithTag(tag).captureToImage().asAndroidBitmap()
            // Its margin on the left: nothing but the picture under the veil.
            val worst = (30 until seen.height - 30).minOf { contrastWithWhite(seen.getPixel(6, it)) }
            assertTrue("$tag $worst", worst >= 4.5)
        }
    }

    private fun contrastWithWhite(pixel: Int): Double {
        fun part(value: Int) = (value / 255.0).let { if (it <= 0.04045) it / 12.92 else ((it + 0.055) / 1.055).pow(2.4) }
        val light = 0.2126 * part(Color.red(pixel)) + 0.7152 * part(Color.green(pixel)) + 0.0722 * part(Color.blue(pixel))
        return 1.05 / (light + 0.05)
    }
}
