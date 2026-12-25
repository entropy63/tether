package app.tether.phone

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import app.tether.phone.input.InputPort
import app.tether.phone.input.InputSession
import app.tether.phone.link.Answer
import app.tether.phone.link.Blocked
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Phase
import app.tether.phone.screen.PictureSink
import app.tether.phone.screen.Quality
import app.tether.phone.screen.ScreenInfo
import app.tether.phone.screen.ScreenOpened
import app.tether.phone.screen.ScreenPacket
import app.tether.phone.screen.ScreenPhase
import app.tether.phone.screen.ScreenPort
import app.tether.phone.screen.ScreenPrefs
import app.tether.phone.screen.ScreenSession
import app.tether.phone.ui.keys.KeysTab
import app.tether.phone.ui.screen.ScreenPreview
import app.tether.phone.ui.screen.ScreenTools
import app.tether.phone.ui.theme.TetherTheme
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

private val INFO = """{"screens":[{"id":0,"name":"Screen 1","primary":true}],"screen":0,"width":1280,"height":720}"""

private fun bytes(vararg of: Int) = ByteArray(of.size) { of[it].toByte() }

/** A PC that answers with [refuse], or else sends [packets] and then nothing. */
private class FakeScreenPort(var refuse: ScreenPhase? = null, vararg packets: ByteArray) : ScreenPort {
    private val queue = ArrayDeque(packets.toList())
    val asked = mutableListOf<String>()
    var keys = 0
    var cuts = 0

    override fun open(ask: String): ScreenOpened {
        asked += ask
        return refuse?.let { ScreenOpened.No(it) } ?: ScreenOpened.Ok(1, ScreenInfo.parse(INFO)!!)
    }

    override fun next(handle: Long) = queue.removeFirstOrNull() ?: ByteArray(0)
    override fun wantKey(handle: Long) { keys++ }
    override fun cut(handle: Long) { cuts++ }
}

private object NoInput : InputPort {
    override fun open(): Answer<Long> = Answer.Ok(1)
    override fun send(handle: Long, events: String): Answer<Blocked?> = Answer.Ok(null)
    override fun close(handle: Long) = Unit
}

/** Takes a delta picture only after a key one, as a decoder does. */
private class FakeSink : PictureSink {
    val pictures = mutableListOf<Boolean>()
    var size: Pair<Int, Int>? = null
    private var started = false
    override fun picture(data: ByteArray, offset: Int, key: Boolean): Boolean {
        started = started || key
        if (started) pictures += key
        return started
    }
    override fun sizes(width: Int, height: Int) { size = width to height }
}

private fun session(port: ScreenPort, sink: PictureSink = FakeSink(), ask: String = "{}") =
    ScreenSession(port, sink, ask, CoroutineScope(Dispatchers.Unconfined), Dispatchers.Unconfined)

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class ScreenPreviewTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun the_packets_of_the_stream() {
        assertNull(ScreenPacket.parse(ByteArray(0)))
        assertTrue((ScreenPacket.parse(bytes(2, 0, 0, 1)) as ScreenPacket.Picture).key)
        assertEquals(ScreenPacket.Hidden(true), ScreenPacket.parse(bytes(3, 'h'.code)))
        assertEquals(ScreenPacket.End(true), ScreenPacket.parse(bytes(5, 's'.code)))
        assertEquals(ScreenPacket.End(false), ScreenPacket.parse(bytes(5, 'f'.code)))
        assertEquals(ScreenPacket.Pointer(1f to 0f), ScreenPacket.parse(bytes(8, 255, 255, 0, 0)))
        assertEquals(ScreenPacket.Pointer(null), ScreenPacket.parse(bytes(8)))
        val sizes = ScreenPacket.parse(bytes(6) + INFO.encodeToByteArray()) as ScreenPacket.Sizes
        assertEquals(1280, sizes.info.width)
    }

    @Test
    fun what_the_choices_may_use_is_never_said_too_low() {
        assertEquals("0.3 GB an hour", Quality.METERED.perHour)
        assertEquals("1.2 GB an hour", Quality.WIFI.perHour)
        assertEquals("3.6 GB an hour", Quality(1080, 60).perHour)
        assertEquals("""{"screen":null,"height":540,"fps":10}""", Quality.METERED.ask(null))
    }

    @Test
    fun a_viewing_asks_for_a_key_picture_once_and_ends_when_the_pc_stops_it() {
        val port = FakeScreenPort(null, bytes(1, 9), bytes(1, 9), bytes(2, 9), bytes(1, 9), bytes(5, 's'.code))
        val sink = FakeSink()
        val viewing = session(port, sink)
        assertEquals(1, port.keys)
        assertEquals(listOf(true, false), sink.pictures)
        assertEquals(1280 to 720, sink.size)
        assertEquals(ScreenPhase.Stopped, viewing.ui.value.phase)
        assertEquals(1, port.cuts)
        viewing.close()
        assertEquals(1, port.cuts)
    }

    @Test
    fun a_stream_that_breaks_off_is_said_to_be_lost() {
        assertEquals(ScreenPhase.Lost, session(FakeScreenPort()).ui.value.phase)
    }

    private var metered = false

    private fun tools(port: ScreenPort): ScreenTools {
        val prefs = ScreenPrefs(RuntimeEnvironment.getApplication())
        return ScreenTools(prefs, { metered }) { decoder, ask -> session(port, decoder, ask) }
    }

    @Test
    fun on_wifi_it_starts_and_the_pc_switch_turned_on_starts_it_again() {
        val port = FakeScreenPort(ScreenPhase.SwitchedOff)
        val tools = tools(port)
        var allowed by mutableStateOf(false)
        compose.setContent { TetherTheme(dark = true) { ScreenPreview(tools, allowed) } }
        compose.waitForIdle()
        assertEquals(1, port.asked.size)
        compose.onNodeWithText("Let the phone see this screen", substring = true).assertExists()
        allowed = true
        compose.waitForIdle()
        assertEquals(2, port.asked.size)
    }

    @Test
    fun on_mobile_data_nothing_starts_before_a_tap() {
        metered = true
        val port = FakeScreenPort(ScreenPhase.Lost)
        val tools = tools(port)
        compose.setContent { TetherTheme(dark = true) { ScreenPreview(tools, allowed = true) } }
        compose.waitForIdle()
        assertTrue(port.asked.isEmpty())
        compose.onNodeWithText("uses mobile data", substring = true).performClick()
        compose.waitForIdle()
        assertEquals(listOf("""{"screen":null,"height":540,"fps":10}"""), port.asked)
    }

    @Test
    fun the_preview_is_off_until_turned_on_and_stays_as_it_was_left() {
        val port = FakeScreenPort(ScreenPhase.Unavailable)
        val tools = tools(port)
        tools.prefs.on = false
        val link = LinkUi(Phase.Online, "Ali-PC", SampleState.copy(input = true, screen = true))
        compose.setContent {
            TetherTheme(dark = true) {
                KeysTab(link, { InputSession(NoInput, CoroutineScope(Dispatchers.Unconfined), Dispatchers.Unconfined) { 0L } }, {}, screen = tools)
            }
        }
        compose.onNodeWithTag("preview").assertDoesNotExist()
        compose.onNodeWithContentDescription("Show the PC's screen").assertIsOff().performClick()
        compose.onNodeWithContentDescription("Show the PC's screen").assertIsOn()
        compose.onNodeWithTag("preview").assertExists()
        assertTrue(tools.prefs.on)
        assertEquals(1, port.asked.size)
    }
}
