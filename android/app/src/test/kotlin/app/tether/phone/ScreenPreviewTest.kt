package app.tether.phone

import app.tether.phone.ui.screen.PaneUi
import app.tether.phone.ui.screen.PreviewSettings
import app.tether.phone.ui.screen.ScreenPane
import app.tether.phone.link.ScreenScale
import app.tether.phone.link.Command
import app.tether.phone.ui.screen.FullScreenContent
import app.tether.phone.ui.screen.FullActions
import app.tether.phone.screen.ScreenUi
import app.tether.phone.screen.PcScreen
import app.tether.phone.input.toJson
import app.tether.phone.input.TouchPhase
import app.tether.phone.input.InputQueue
import app.tether.phone.input.InputEvent
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.geometry.Offset
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.pinch
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpRect
import androidx.compose.ui.unit.dp
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityManager
import android.view.inspector.WindowInspector
import androidx.compose.runtime.Recomposer
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.LayoutDirection
import app.tether.phone.ui.screen.Faded
import app.tether.phone.input.InputPort
import app.tether.phone.input.InputSession
import app.tether.phone.input.MouseButton
import app.tether.phone.input.PcModifier
import app.tether.phone.input.Zoom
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
import app.tether.phone.ui.keys.TouchFeel
import app.tether.phone.ui.screen.ScreenPreview
import app.tether.phone.ui.screen.ScreenTools
import app.tether.phone.ui.theme.TetherTheme
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.atomic.AtomicBoolean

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

/** A PC whose picture stands still until the viewing ends. */
private class StillPort : ScreenPort {
    private val showing = AtomicBoolean()
    private val ended = CountDownLatch(1)
    override fun open(ask: String): ScreenOpened = ScreenOpened.Ok(1, ScreenInfo.parse(INFO)!!)
    override fun next(handle: Long): ByteArray {
        if (showing.compareAndSet(false, true)) return bytes(3, 0)
        ended.await()
        return ByteArray(0)
    }
    override fun wantKey(handle: Long) = Unit
    override fun cut(handle: Long) = ended.countDown()
}

/** A PC with two screens, whose picture stands still until something is put in [packets]. */
private class TwoScreensPort : ScreenPort {
    val asked = CopyOnWriteArrayList<String>()
    val packets = LinkedBlockingQueue<ByteArray>()
    @Volatile var refuse: ScreenPhase? = null

    override fun open(ask: String): ScreenOpened {
        asked += ask
        refuse?.let { return ScreenOpened.No(it) }
        val screens = listOf(
            PcScreen(0, "Screen 1", true, 0, 0, 1920, 1080), PcScreen(1, "Screen 2", false, 1920, 0, 1920, 1080),
        )
        packets += bytes(3, 0)
        return ScreenOpened.Ok(1, ScreenInfo(screens, 0, 1280, 720))
    }
    override fun next(handle: Long): ByteArray = packets.take()
    override fun wantKey(handle: Long) = Unit
    override fun cut(handle: Long) { packets += ByteArray(0) }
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
        assertEquals(ScreenPacket.End(false, blind = true), ScreenPacket.parse(bytes(5, 'b'.code)))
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
        assertEquals("3.9 GB an hour", Quality(1440, 30).perHour)
        assertEquals("6.2 GB an hour", Quality(1440, 60).perHour)
        // The numbers of the PC (tether-link screen.rs).
        assertEquals(listOf(540_000, 2_500_000, 8_000_000, 8_500_000), listOf(Quality.METERED, Quality.WIFI, Quality(1080, 60), Quality(1440, 30)).map { it.bitrate })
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
    fun a_pc_that_gives_up_before_its_first_picture_is_said_to_have_none() {
        val failed = bytes(5, 'f'.code)
        assertEquals(ScreenPhase.NoPicture, session(FakeScreenPort(null, failed)).ui.value.phase)
        val nothing = session(FakeScreenPort(null, bytes(5, 'b'.code)))
        assertEquals(ScreenPhase.NothingToSee, nothing.ui.value.phase)
        assertEquals(ScreenPhase.Lost, session(FakeScreenPort(null, bytes(2, 9), failed)).ui.value.phase)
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

    @Test
    fun a_scale_on_trial_is_kept_or_taken_back_from_under_the_picture() {
        val run = mutableListOf<Command>()
        val scale = ScreenScale(0, 0, 125, 150, listOf(100, 125, 150), undo = 150)
        compose.setContent {
            TetherTheme(dark = true) {
                ScreenPane(PaneUi(ScreenUi(), Quality.WIFI, scale = scale), { _, _ -> }, {}, {}, run = { run += it })
            }
        }
        compose.onNodeWithText("Keep 125%").performClick()
        compose.onNodeWithText("Back to 150%").performClick()
        assertEquals(listOf(Command.KeepScale, Command.SetScale(0, 0, 150)), run)
    }

    @Test
    fun only_another_scale_than_the_one_in_use_is_asked_for() {
        val run = mutableListOf<Command>()
        val scale = ScreenScale(-1920, 0, 150, 150, listOf(100, 125, 150, 175, 200))
        compose.setContent {
            TetherTheme(dark = true) {
                PreviewSettings(Quality.WIFI, false, {}, scale) { run += it }
            }
        }
        compose.onNodeWithText("150%").performClick()
        compose.onNodeWithText("200%").performClick()
        assertEquals(listOf<Command>(Command.SetScale(-1920, 0, 200)), run)
    }

    private var phase by mutableStateOf(ScreenPhase.Showing)

    private fun pane(
        count: Int,
        scale: ScreenScale? = null,
        high: Dp = 400.dp,
        asked: MutableList<String> = mutableListOf(),
        name: (Int) -> String = { "Screen ${it + 1}" },
        text: Float = 1f,
    ) {
        val screens = (0 until count).map { PcScreen(it, name(it), it == 0, it * 1920, 0, 1920, 1080) }
        val info = ScreenInfo(screens, 0, 1280, 720)
        compose.setContent {
            val ui = PaneUi(ScreenUi(phase, info.takeIf { phase == ScreenPhase.Showing }), Quality.WIFI, false, scale, screens, screens[0])
            val density = LocalDensity.current.density
            CompositionLocalProvider(LocalDensity provides Density(density, text)) {
                TetherTheme(dark = true) {
                    Box(Modifier.height(high)) {
                        ScreenPane(
                            ui, { _, _ -> }, {}, { asked += "settings" }, fullScreen = { asked += "full" },
                            pick = { asked += "pick" },
                        )
                    }
                }
            }
        }
        compose.waitForIdle()
    }

    private fun box(node: SemanticsNodeInteraction) = node.getUnclippedBoundsInRoot()

    @Test
    fun the_full_screen_button_is_under_the_picture_and_the_screen_first_in_the_row() {
        val asked = mutableListOf<String>()
        pane(2, asked = asked)
        val full = compose.onNodeWithContentDescription("Full screen")
        assertTrue(box(full).top >= box(compose.onNodeWithTag("preview")).bottom)
        assertEquals(48f, (box(full).right - box(full).left).value, 0.5f)
        full.performClick()
        compose.onNodeWithText("Screen 1").performClick()
        assertEquals(listOf("full", "pick"), asked)
        assertTrue(box(compose.onNodeWithText("Screen 1")).left < box(compose.onNodeWithText("720p · 30")).left)
    }

    @Test
    fun the_row_takes_a_finger_on_48_dp_of_height() {
        val asked = mutableListOf<String>()
        pane(2, asked = asked)
        for (node in listOf(compose.onNodeWithText("Screen 1"), compose.onNodeWithContentDescription("Full screen"))) {
            node.performTouchInput { click(Offset(width / 2f, -3.dp.toPx())) }
            node.performTouchInput { click(Offset(width / 2f, height + 3.dp.toPx())) }
        }
        assertEquals(listOf("pick", "pick", "full", "full"), asked)
    }

    /** Whether all of [text] is to be read. */
    private fun whole(text: String): Boolean {
        val found = mutableListOf<TextLayoutResult>()
        compose.onNodeWithText(text, useUnmergedTree = true)
            .performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(found) }
        return found.single().let { !it.isLineEllipsized(0) && it.multiParagraph.maxIntrinsicWidth <= it.layoutInput.constraints.maxWidth }
    }

    /** Whether all of [text] is to be read, on one line or more, and no word is broken. */
    private fun read(text: String): Boolean {
        val found = mutableListOf<TextLayoutResult>()
        compose.onNodeWithText(text, useUnmergedTree = true)
            .performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(found) }
        return found.single().let { it.lineCount <= text.split(" ").size && !it.isLineEllipsized(it.lineCount - 1) }
    }

    private val scaled = ScreenScale(0, 0, 150, 150, listOf(100, 125, 150))

    @Test
    fun the_name_the_pc_gives_its_main_screen_is_whole() = mainScreen(text = 1f)

    @Test
    fun the_name_the_pc_gives_its_main_screen_is_whole_in_large_text_too() = mainScreen(text = 2f)

    @Test
    @Config(qualifiers = "w360dp-h800dp-xhdpi")
    fun the_name_the_pc_gives_its_main_screen_is_whole_on_a_smaller_phone() = mainScreen(text = 1f)

    private fun mainScreen(text: Float) {
        pane(2, scaled, name = { if (it == 0) "Main screen" else "Screen 2" }, text = text)
        for (each in listOf("Main screen", "720p · 30", "Scale 150%")) assertTrue(each, whole(each))
        // All in one line.
        assertEquals(box(compose.onNodeWithText("Main screen")).top, box(compose.onNodeWithContentDescription("Full screen")).top)
    }

    @Test
    @Config(qualifiers = "w312dp-h800dp-xhdpi")
    fun on_a_narrow_phone_with_large_text_everything_is_read_and_touched() {
        val asked = mutableListOf<String>()
        pane(2, scaled, asked = asked, text = 2f)
        for (text in listOf("Screen 1", "720p · 30", "Scale 150%")) {
            assertTrue(text, whole(text))
            compose.onNodeWithText(text).performClick()
        }
        compose.onNodeWithContentDescription("Full screen").performClick()
        assertEquals(listOf("pick", "settings", "settings", "full"), asked)
        assertTrue(box(compose.onNodeWithContentDescription("Full screen")).right <= 298.dp)
    }

    @Test
    fun a_long_name_leaves_the_others_their_room() {
        pane(2, scaled, name = { "A monitor with a very long name $it" })
        for (text in listOf("720p · 30", "Scale 150%")) assertTrue(text, whole(text))
        assertTrue(box(compose.onNodeWithContentDescription("Full screen")).right <= 398.dp)
    }

    @Test
    fun with_one_screen_there_is_nothing_to_choose() {
        pane(1)
        compose.onNodeWithText("Screen 1").assertDoesNotExist()
    }

    @Test
    fun a_scale_on_trial_leaves_only_its_two_buttons_and_full_screen() {
        pane(2, ScreenScale(0, 0, 125, 150, listOf(100, 125, 150), undo = 150))
        compose.onNodeWithText("Screen 1").assertDoesNotExist()
        compose.onNodeWithText("720p · 30").assertDoesNotExist()
        compose.onNodeWithText("Keep 125%").assertExists()
        compose.onNodeWithContentDescription("Full screen").assertExists()
    }

    @Test
    @Config(qualifiers = "w220dp-h800dp-xhdpi")
    fun short_of_room_the_button_stands_beside_the_picture() {
        pane(2, high = 170.dp)
        val (picture, full) = box(compose.onNodeWithTag("preview")) to box(compose.onNodeWithContentDescription("Full screen"))
        assertTrue(full.left >= picture.right)
        assertEquals(picture.bottom.value, full.bottom.value, 1f)
        assertTrue(full.right <= 220.dp)
    }

    /** The picture's bounds, in dp, while connecting and while showing. */
    private fun stands(high: Dp): DpRect {
        phase = ScreenPhase.Connecting
        pane(2, high = high)
        val connecting = box(compose.onNodeWithTag("preview"))
        phase = ScreenPhase.Showing
        compose.waitForIdle()
        val showing = box(compose.onNodeWithTag("preview"))
        assertEquals(connecting, showing)
        return showing
    }

    @Test
    @Config(qualifiers = "w384dp-h800dp-xhdpi")
    fun in_a_low_window_the_picture_is_in_the_middle_and_the_button_at_the_edge() {
        val picture = stands(high = 120.dp)
        assertEquals(192f, (picture.left + picture.right).value / 2, 0.5f)
        val full = box(compose.onNodeWithContentDescription("Full screen"))
        assertEquals(384f - 14, full.right.value, 0.5f)
        assertEquals(picture.bottom.value, full.bottom.value, 0.5f)
    }

    @Test
    @Config(qualifiers = "w384dp-h800dp-xhdpi")
    fun in_a_low_window_the_picture_gives_way_no_more_than_the_button_needs() {
        // 170 high and 302 wide: in the middle it would leave 41.
        val picture = stands(high = 170.dp)
        assertEquals(384f - 14 - 56, picture.right.value, 0.5f)
        assertEquals(302f, (picture.right - picture.left).value, 1f)
    }

    @Test
    @Config(qualifiers = "w220dp-h800dp-xhdpi")
    fun on_a_narrow_phone_the_picture_does_not_jump_either() {
        stands(high = 170.dp)
        phase = ScreenPhase.Connecting
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Full screen").assertDoesNotExist()
    }

    @Test
    @Config(qualifiers = "w360dp-h800dp-xhdpi")
    fun the_row_does_not_move_while_the_picture_starts_again() {
        pane(2, scaled, name = { if (it == 0) "Main screen" else "Screen 2" }, text = 1.2f)
        fun row() = listOf("Main screen", "720p · 30", "Scale 150%").map { box(compose.onNodeWithText(it)) }
        val showing = row()
        phase = ScreenPhase.Connecting
        compose.waitForIdle()
        assertEquals(showing, row())
    }

    @Test
    fun a_screen_reader_hears_which_screen_is_shown() {
        pane(2)
        compose.onNodeWithContentDescription("Screen to show, Screen 1").assertExists()
    }

    @Test
    fun the_chosen_screen_is_asked_for_and_holds_when_the_preview_was_away() {
        val port = FakeScreenPort(ScreenPhase.Lost)
        val tools = tools(port)
        tools.prefs.on = true
        var chosen by mutableStateOf<Int?>(null)
        var here by mutableStateOf(true)
        compose.setContent {
            TetherTheme(dark = true) { if (here) ScreenPreview(tools, true, chosen = chosen, choose = { chosen = it }) }
        }
        compose.waitForIdle()
        chosen = 1
        compose.waitForIdle()
        here = false
        compose.waitForIdle()
        here = true
        compose.waitForIdle()
        assertEquals(listOf("null", "1", "1"), port.asked.map(::screenIn))
    }

    private fun screenIn(ask: String) = Regex(""""screen":(\w+)""").find(ask)!!.groupValues[1]

    private fun slow(port: ScreenPort) = ScreenTools(ScreenPrefs(RuntimeEnvironment.getApplication()), { false }) { decoder, ask ->
        ScreenSession(port, decoder, ask, CoroutineScope(Dispatchers.IO), Dispatchers.IO)
    }

    /** What the sheet asked for. */
    private val picks = mutableListOf<Int>()

    /** The preview of a PC with two screens, its sheet open. */
    private fun picking(port: TwoScreensPort): (Boolean) -> Unit {
        val tools = slow(port)
        var allowed by mutableStateOf(true)
        var chosen by mutableStateOf<Int?>(null)
        compose.setContent {
            TetherTheme(dark = true) {
                ScreenPreview(tools, allowed, chosen = chosen, choose = {
                    chosen = it
                    picks += it
                })
            }
        }
        open("Screen 1")
        return { allowed = it }
    }

    private fun there(text: String) = compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()

    /** Open the sheet from the row, where [name] is the screen shown. */
    private fun open(name: String) {
        compose.waitUntil(10_000) { there(name) }
        compose.onNodeWithText(name).performClick()
        compose.onNodeWithText("Screen to show").assertExists()
    }

    private fun closed() = compose.waitUntil(10_000) { !there("Screen to show") }

    @Test
    fun a_tap_in_the_sheet_asks_for_that_screen_and_closes_it() {
        val port = TwoScreensPort()
        picking(port)
        compose.onNodeWithText("Screen 2").performClick()
        closed()
        compose.waitUntil(10_000) { port.asked.size == 2 }
        assertEquals(listOf("null", "1"), port.asked.map(::screenIn))
    }

    @Test
    fun a_tap_on_the_screen_already_shown_does_not_start_the_picture_again() {
        val port = TwoScreensPort()
        picking(port)
        compose.onNode(hasText("Screen 1") and isSelected()).performClick()
        closed()
        assertEquals(emptyList<Int>(), picks)
        assertEquals(1, port.asked.size)
    }

    @Test
    fun a_screen_the_pc_cannot_open_can_be_left_for_another() {
        val port = TwoScreensPort()
        picking(port)
        port.refuse = ScreenPhase.NoPicture
        compose.onNodeWithText("Screen 2").performClick()
        closed()
        compose.waitUntil(10_000) { there("The PC couldn't make a picture of its screen. Tap to try again.") }
        // The row names the one that was chosen, and the sheet marks it.
        open("Screen 2")
        compose.onNode(hasText("Screen 2") and isSelected()).assertExists()
        port.refuse = null
        compose.onNodeWithText("Screen 1").performClick()
        compose.waitUntil(10_000) { port.asked.size == 3 }
        assertEquals(listOf("null", "1", "0"), port.asked.map(::screenIn))
    }

    @Test
    fun the_sheet_goes_when_the_other_screen_is_unplugged() {
        val port = TwoScreensPort()
        val allow = picking(port)
        port.packets += bytes(6) + INFO.encodeToByteArray()
        closed()
        compose.waitUntil(10_000) { !there("Screen 1") }
        compose.onNodeWithText("720p · 30").assertExists()
        // Nor does it come back while the PC says nothing.
        port.refuse = ScreenPhase.Lost
        allow(false)
        compose.waitForIdle()
        allow(true)
        compose.waitForIdle()
        compose.waitUntil(10_000) { port.asked.size == 2 }
        compose.waitForIdle()
        compose.onNodeWithText("Screen 1").assertDoesNotExist()
    }

    @Test
    fun the_sheet_stays_when_the_picture_starts_again() {
        val port = TwoScreensPort()
        val allow = picking(port)
        port.refuse = ScreenPhase.Lost
        allow(false)
        compose.waitForIdle()
        allow(true)
        compose.waitForIdle()
        compose.waitUntil(10_000) { port.asked.size == 2 }
        compose.waitForIdle()
        compose.onNodeWithText("Screen to show").assertExists()
        compose.onNodeWithText("Screen 2").performClick()
        compose.waitUntil(10_000) { port.asked.size == 3 }
        assertEquals("1", screenIn(port.asked.last()))
    }

    @Test
    fun the_screens_are_known_as_long_as_the_page_is_open_and_the_pc_the_same() {
        val port = TwoScreensPort()
        val tools = slow(port)
        tools.prefs.on = true
        fun pc(name: String) = LinkUi(Phase.Online, name, SampleState.copy(input = true, screen = true))
        var link by mutableStateOf(pc("My-PC"))
        var here by mutableStateOf(true)
        compose.setContent {
            TetherTheme(dark = true) {
                if (here) {
                    KeysTab(link, { InputSession(NoInput, CoroutineScope(Dispatchers.Unconfined), Dispatchers.Unconfined) { 0L } }, {}, screen = tools)
                }
            }
        }
        val switch = compose.onNodeWithContentDescription("Show the PC's screen")
        /** The preview away and back, with a PC that says nothing: whether the row still has its screens. */
        fun known(away: (Boolean) -> Unit): Boolean {
            val before = port.asked.size
            away(true)
            compose.waitForIdle()
            away(false)
            compose.waitForIdle()
            compose.waitUntil(10_000) { port.asked.size > before }
            compose.waitForIdle()
            return there("Screen 1")
        }
        compose.waitUntil(10_000) { there("Screen 1") }
        port.refuse = ScreenPhase.Lost
        assertTrue(known { switch.performClick() })
        assertFalse(known {
            if (it) switch.performClick()
            else {
                link = pc("Other-PC")
                switch.performClick()
            }
        })
        // Known again, and then the page is left.
        port.refuse = null
        known { switch.performClick() }
        compose.waitUntil(10_000) { there("Screen 1") }
        port.refuse = ScreenPhase.Lost
        assertFalse(known { here = !it })
    }

    private val main = PcScreen(0, "Screen 1", true, x = -1920, y = 0, width = 1920, height = 1080)

    /** The PC's pointer in [full]. */
    private var at by mutableStateOf<Pair<Float, Float>?>(null)

    /** The room of [full], all there is unless said. */
    private var high by mutableStateOf(Dp.Unspecified)

    private fun full(
        touch: Boolean,
        sent: MutableList<InputEvent>,
        actions: FullActions? = null,
        fill: Boolean = false,
        pointer: Pair<Float, Float>? = null,
        screens: List<PcScreen> = listOf(main),
        menuAtFirst: Boolean = false,
        phase: ScreenPhase = ScreenPhase.Showing,
        size: Pair<Int, Int> = 1280 to 720,
        direction: LayoutDirection = LayoutDirection.Ltr,
        text: Float = 1f,
    ) {
        val info = ScreenInfo(screens, 0, size.first, size.second).takeIf { phase == ScreenPhase.Showing }
        val pane = PaneUi(ScreenUi(phase, info), Quality.WIFI, screens = screens, shown = screens[0])
        at = pointer
        compose.setContent {
            val density = LocalDensity.current.density
            CompositionLocalProvider(LocalDensity provides Density(density, text), LocalLayoutDirection provides direction) {
                TetherTheme(dark = true) {
                    Box(Modifier.height(high)) {
                        FullScreenContent(
                            pane, touch, { _, _ -> }, actions ?: FullActions(send = { sent += it }), menuAtFirst, fill,
                            pointer = { at },
                        )
                    }
                }
            }
        }
    }

    @Test
    @Config(qualifiers = "w800dp-h450dp-land-xhdpi")
    fun fingers_on_the_picture_are_fingers_on_that_screen_of_the_pc() {
        val sent = mutableListOf<InputEvent>()
        full(touch = true, sent)
        compose.onNodeWithTag("full picture").performTouchInput {
            down(0, Offset(width / 2f, height / 2f))
            down(1, Offset(0f, 0f))
            moveTo(0, Offset(width.toFloat() + 50, height / 2f))
            up(1)
            up(0)
        }
        compose.waitForIdle()
        assertEquals(
            listOf(
                InputEvent.Touch(0, TouchPhase.Down, -960, 540),
                InputEvent.Touch(1, TouchPhase.Down, -1920, 0),
                // Past the edge it stays on the edge.
                InputEvent.Touch(0, TouchPhase.Move, -1, 540),
                InputEvent.Touch(1, TouchPhase.Up, -1920, 0),
                InputEvent.Touch(0, TouchPhase.Up, -1, 540),
            ),
            sent,
        )
    }

    @Test
    @Config(qualifiers = "w800dp-h450dp-land-xhdpi")
    fun as_a_touchpad_the_picture_moves_the_pointer() {
        val sent = mutableListOf<InputEvent>()
        full(touch = false, sent)
        compose.onNodeWithTag("full").performTouchInput {
            down(Offset(200f, 200f))
            repeat(5) { moveBy(Offset(20f, 0f)) }
            up()
        }
        compose.waitForIdle()
        assertTrue(sent.isNotEmpty())
        assertTrue(sent.all { it is InputEvent.Move && it.dx > 0 })
    }

    @Test
    @Config(qualifiers = "w800dp-h450dp-land-xhdpi")
    fun as_a_touchpad_it_zooms_middle_clicks_and_is_as_quick_as_asked() {
        val sent = mutableListOf<InputEvent>()
        var total = 0
        val zoom = object : Zoom {
            override fun allowed() = true
            override fun by(notches: Int) { total += notches }
            override fun done() = Unit
        }
        var feel by mutableStateOf(TouchFeel(zoom = zoom, middle = true))
        val info = ScreenInfo(listOf(main), 0, 1280, 720)
        compose.setContent {
            TetherTheme(dark = true) {
                FullScreenContent(
                    PaneUi(ScreenUi(ScreenPhase.Showing, info), Quality.WIFI), false, { _, _ -> },
                    FullActions(send = { sent += it }, feel = feel),
                )
            }
        }
        val pad = compose.onNodeWithTag("full")
        pad.performTouchInput {
            pinch(center - Offset(40f, 0f), center - Offset(200f, 0f), center + Offset(40f, 0f), center + Offset(200f, 0f))
        }
        compose.waitForIdle()
        assertTrue("$total", total >= 3)
        assertTrue(sent.isEmpty())
        pad.performTouchInput {
            for (id in 0..2) down(id, Offset(100f + id * 100f, 100f))
            for (id in 0..2) up(id)
        }
        compose.waitForIdle()
        assertEquals(listOf<InputEvent>(InputEvent.Click(MouseButton.Middle)), sent)

        fun far(): Int {
            sent.clear()
            pad.performTouchInput {
                down(Offset(200f, 200f))
                repeat(5) { moveBy(Offset(20f, 0f)) }
                up()
            }
            compose.waitForIdle()
            return sent.sumOf { (it as InputEvent.Move).dx }
        }
        val usual = far()
        feel = TouchFeel(sensitivity = 2f)
        compose.waitForIdle()
        assertTrue(far() in usual * 2 - 2..usual * 2 + 2)
    }

    /** What reached the pretend PC. */
    private class Heard : InputPort {
        val messages = CopyOnWriteArrayList<String>()
        override fun open(): Answer<Long> = Answer.Ok(1)
        override fun send(handle: Long, events: String): Answer<Blocked?> = Answer.Ok(null).also { messages += events }
        override fun close(handle: Long) = Unit

        /** Everything since the last time, as one list. */
        fun all() = messages.joinToString("") { it.removeSurrounding("[", "]") + ";" }
            .also { messages.clear() }
    }

    private fun said(vararg events: InputEvent) = events.joinToString("") { listOf(it).toJson().removeSurrounding("[", "]") + ";" }

    private fun tab(link: () -> LinkUi, port: InputPort, tools: ScreenTools? = null) = compose.setContent {
        TetherTheme(dark = true) {
            KeysTab(link(), { InputSession(port, CoroutineScope(Dispatchers.Unconfined), Dispatchers.Unconfined) { 0L } }, {}, screen = tools)
        }
    }

    private fun pinch(tag: String) {
        compose.onNodeWithTag(tag).performTouchInput {
            pinch(center - Offset(40f, 0f), center - Offset(200f, 0f), center + Offset(40f, 0f), center + Offset(200f, 0f))
        }
        compose.waitForIdle()
    }

    @Test
    fun the_pad_zooms_and_middle_clicks_only_where_the_pc_can() {
        fun can(modifiers: Boolean, middle: Boolean) =
            LinkUi(Phase.Online, "My-PC", SampleState.copy(input = true, modifiers = modifiers, middle = middle))
        var link by mutableStateOf(can(modifiers = false, middle = false))
        val port = Heard()
        tab({ link }, port)
        fun both(): Pair<Boolean, Boolean> {
            compose.waitForIdle()
            pinch("touchpad")
            compose.onNodeWithTag("touchpad").performTouchInput {
                for (id in 0..2) down(id, Offset(100f + id * 100f, 100f))
                for (id in 0..2) up(id)
            }
            compose.waitForIdle()
            val heard = port.all()
            return ("\"ctrl\"" in heard) to ("\"middle\"" in heard)
        }
        assertEquals(false to false, both())
        link = can(modifiers = true, middle = false)
        assertEquals(true to false, both())
        link = can(modifiers = false, middle = true)
        assertEquals(false to true, both())
        link = can(modifiers = true, middle = true)
        assertEquals(true to true, both())
    }

    @Test
    fun an_older_pc_is_asked_for_1080p_in_place_of_1440p() {
        assertEquals(listOf(540, 720, 1080), Quality.heights(p1440 = false))
        assertEquals(listOf(540, 720, 1080, 1440), Quality.heights(p1440 = true))
        assertEquals(Quality(1080, 60), Quality(1440, 60).on(p1440 = false))
        assertEquals(Quality(1440, 60), Quality(1440, 60).on(p1440 = true))
        for (each in listOf(Quality.WIFI, Quality.METERED, Quality(1080, 15))) {
            assertEquals(each to each, each.on(p1440 = false) to each.on(p1440 = true))
        }
    }

    private fun tall() = tools(FakeScreenPort(ScreenPhase.Lost)).prefs.apply {
        on = true
        save(false, Quality(1440, 30))
    }

    private fun online(p1440: Boolean, volume: Int = 42) =
        LinkUi(Phase.Online, "My-PC", SampleState.copy(volume = volume, input = true, screen = true, p1440 = p1440))

    @Test
    fun the_choice_of_1440p_waits_for_a_pc_that_can() {
        val prefs = tall()
        assertEquals(Quality(1440, 30), prefs.quality(false))
        val port = FakeScreenPort(ScreenPhase.Lost)
        var link by mutableStateOf(online(p1440 = false))
        tab({ link }, NoInput, tools(port))
        compose.waitForIdle()
        assertEquals(listOf(Quality(1080, 30).ask(null)), port.asked)
        compose.onNodeWithText("1080p · 30").assertExists()

        compose.onNodeWithContentDescription("Preview settings").performClick()
        compose.onNodeWithText("1440p").assertDoesNotExist()
        compose.onNodeWithText("1080p").assertIsSelected()
        compose.onNodeWithText("Uses at most 2.3 GB an hour", substring = true).assertExists()
        // Another rate is no other height, and neither is a tap on the one that is marked.
        compose.onNodeWithText("60").performClick()
        compose.onNodeWithText("1080p").performClick()
        compose.waitForIdle()
        assertEquals(listOf(Quality(1080, 30).ask(null), Quality(1080, 60).ask(null)), port.asked)
        assertEquals(Quality(1440, 60), prefs.quality(false))

        port.asked.clear()
        link = LinkUi(Phase.Connecting, "My-PC")
        compose.waitForIdle()
        assertTrue(port.asked.isEmpty())
        link = online(p1440 = true)
        compose.waitForIdle()
        assertEquals(listOf(Quality(1440, 60).ask(null)), port.asked)
        compose.onNodeWithText("1440p · 60").assertExists()

        // Another one is a choice, also with a PC that knows fewer.
        link = online(p1440 = false)
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Preview settings").performClick()
        compose.onNodeWithText("720p").performClick()
        compose.waitForIdle()
        assertEquals(Quality(720, 60), prefs.quality(false))
    }

    @Test
    fun a_pc_that_is_known_late_is_asked_once() {
        tall()
        val port = FakeScreenPort(ScreenPhase.Lost)
        var link by mutableStateOf(LinkUi(Phase.Connecting, "My-PC", lastState = online(p1440 = false).state))
        tab({ link }, NoInput, tools(port))
        compose.waitForIdle()
        assertTrue(port.asked.isEmpty())
        link = online(p1440 = true)
        compose.waitForIdle()
        link = online(p1440 = true, volume = 43)
        compose.waitForIdle()
        assertEquals(listOf(Quality(1440, 30).ask(null)), port.asked)
    }

    @Test
    fun a_pc_that_can_is_asked_for_1440p() {
        val port = FakeScreenPort(ScreenPhase.Lost)
        val tools = tools(port)
        tools.prefs.on = true
        tab({ online(p1440 = true) }, NoInput, tools)
        compose.onNodeWithContentDescription("Preview settings").performClick()
        compose.onNodeWithText("1440p").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("1440p").assertIsSelected()
        assertEquals(listOf(Quality.WIFI.ask(null), Quality(1440, 30).ask(null)), port.asked)
        assertEquals(Quality(1440, 30), tools.prefs.quality(false))
        assertEquals(Quality.METERED, tools.prefs.quality(true))
    }

    /** The full screen of a tab whose Ctrl was tapped [taps] times, pinched once. */
    private fun pinchInFullScreen(taps: Int): String {
        val prefs = ScreenPrefs(RuntimeEnvironment.getApplication())
        val tools = ScreenTools(prefs, { false }) { decoder, ask ->
            ScreenSession(StillPort(), decoder, ask, CoroutineScope(Dispatchers.IO), Dispatchers.IO)
        }
        tools.prefs.on = true
        tools.prefs.touch = false
        val port = Heard()
        val state = SampleState.copy(input = true, modifiers = true, middle = true, screen = true)
        tab({ LinkUi(Phase.Online, "My-PC", state) }, port, tools)
        repeat(taps) { compose.onNodeWithTag("toggle-ctrl").performClick() }
        compose.waitUntil(10_000) {
            compose.onAllNodesWithContentDescription("Full screen").fetchSemanticsNodes().isNotEmpty()
        }
        compose.onNodeWithContentDescription("Full screen").performClick()
        compose.waitForIdle()
        port.all()
        pinch("full")
        return port.all()
    }

    @Test
    fun a_once_is_used_up_when_the_fingers_leave_the_full_screen() {
        val heard = pinchInFullScreen(taps = 1)
        assertTrue(heard, heard.startsWith(said(InputEvent.Hold(PcModifier.Ctrl, true)).dropLast(1)))
        assertTrue(heard, heard.endsWith(said(InputEvent.Hold(PcModifier.Ctrl, false))))
    }

    @Test
    fun a_locked_ctrl_stays_when_the_fingers_leave_the_full_screen() {
        val heard = pinchInFullScreen(taps = 2)
        assertTrue(heard, "\"scroll\"" in heard)
        assertTrue(heard, "\"down\":false" !in heard)
    }

    @Test
    @Config(qualifiers = "w800dp-h450dp-land-xhdpi")
    fun the_options_switch_how_touch_works_and_leave() {
        val asked = mutableListOf<String>()
        full(
            touch = false, mutableListOf(),
            FullActions(
                touchMode = { asked += "touch $it" },
                settings = { asked += "settings" },
                exit = { asked += "exit" },
            ),
        )
        compose.onNodeWithContentDescription("Options").performClick()
        compose.onNodeWithText("Touch").performClick()
        compose.onNodeWithText("Preview settings").performClick()
        compose.onNodeWithContentDescription("Options").performClick()
        compose.onNodeWithText("Exit full screen").performClick()
        assertEquals(listOf("touch true", "settings", "exit"), asked)
    }

    /** The PC's pixel under a touch at [at] of the view, in Fill. */
    private fun touched(at: Offset): Pair<Int, Int> {
        val sent = mutableListOf<InputEvent>()
        full(touch = true, sent, fill = true)
        compose.onNodeWithTag("full").performTouchInput { down(Offset(width * at.x, height * at.y)); up() }
        compose.waitForIdle()
        return (sent.first() as InputEvent.Touch).let { it.x to it.y }
    }

    // 800 by 450 is 16:9; at 400 high the picture is 450 high and 25 are cut above and below.
    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun in_fill_a_touch_lands_on_what_is_under_the_finger() {
        val (x, y) = touched(Offset(0.5f, 0.5f))
        assertEquals(-960f, x.toFloat(), 2f)
        assertEquals(540f, y.toFloat(), 2f)
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun in_fill_the_corner_is_where_the_cut_is() {
        val (x, y) = touched(Offset(0f, 0f))
        assertEquals(-1920f, x.toFloat(), 2f)
        assertEquals(25f / 450 * 1080, y.toFloat(), 3f)
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun the_handle_slides_the_picture_only_with_fill_and_touch() {
        full(touch = true, mutableListOf(), fill = true)
        fun top() = compose.onNodeWithTag("full picture").getUnclippedBoundsInRoot().top.value
        assertEquals(-25f, top(), 1f)
        compose.onNodeWithContentDescription("Slide the picture").performTouchInput {
            down(center); repeat(10) { moveBy(Offset(0f, 20.dp.toPx())) }; up()
        }
        compose.waitForIdle()
        assertEquals(0f, top(), 1f)
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun as_a_touchpad_the_picture_follows_the_pointer_and_has_no_handle() {
        full(touch = false, mutableListOf(), fill = true, pointer = 0.5f to 1f)
        compose.onNodeWithContentDescription("Slide the picture").assertDoesNotExist()
        assertEquals(-50f, compose.onNodeWithTag("full picture").getUnclippedBoundsInRoot().top.value, 1f)
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun the_menu_chooses_fit_or_fill_and_the_screen() {
        val asked = mutableListOf<String>()
        full(
            touch = false, mutableListOf(),
            FullActions(fill = { asked += "fill $it" }, screen = { asked += "screen $it" }),
            screens = listOf(main, main.copy(id = 1, name = "Screen 2", x = 0)),
        )
        compose.onNodeWithContentDescription("Options").performClick()
        compose.onNodeWithText("Fit").assertIsSelected()
        compose.onNodeWithText("Fill").performScrollTo().performClick()
        compose.onNodeWithText("Screen 2").performScrollTo().performClick()
        assertEquals(listOf("fill true", "screen 1"), asked)
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun the_buttons_fade_on_the_picture_and_a_tap_on_a_faded_one_works() {
        compose.mainClock.autoAdvance = false
        full(touch = false, mutableListOf(), fill = true)
        fun faded() = compose.onNodeWithTag("side buttons").fetchSemanticsNode().config[Faded]
        compose.mainClock.advanceTimeBy(2_500)
        assertFalse(faded())
        compose.mainClock.advanceTimeBy(1_000)
        assertTrue(faded())
        compose.onNodeWithContentDescription("Options").performClick()
        compose.mainClock.advanceTimeBy(5_000)
        assertFalse("not with the menu open", faded())
        compose.onNodeWithText("Exit full screen").assertExists()
    }

    @Test
    @Config(qualifiers = "w900dp-h400dp-land-xhdpi")
    fun the_buttons_do_not_fade_on_a_bar() {
        compose.mainClock.autoAdvance = false
        full(touch = false, mutableListOf())
        compose.mainClock.advanceTimeBy(10_000)
        assertFalse(compose.onNodeWithTag("side buttons").fetchSemanticsNode().config[Faded])
    }

    @Test
    fun the_choice_of_fill_is_kept_and_starts_as_fit() {
        val app = RuntimeEnvironment.getApplication()
        assertFalse(ScreenPrefs(app).fill)
        ScreenPrefs(app).fill = true
        assertTrue(ScreenPrefs(app).fill)
    }

    /** Everything on the way to the PC, in Fill. */
    private fun heard(act: () -> Unit): List<InputEvent> {
        val sent = mutableListOf<InputEvent>()
        full(touch = true, sent, fill = true)
        act()
        compose.waitForIdle()
        return sent
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun in_fill_two_fingers_are_two_fingers_also_after_sliding() {
        val sent = heard {
            slide(20.dp)
            compose.onNodeWithTag("full").performTouchInput {
                down(0, Offset(width / 2f, 0f))
                down(1, Offset(0f, 200.dp.toPx()))
                up(1)
                up(0)
            }
        }
        // Slid to its upper edge: the first row of the PC is the first of the phone.
        assertEquals(
            listOf(
                InputEvent.Touch(0, TouchPhase.Down, -960, 0), InputEvent.Touch(1, TouchPhase.Down, -1920, 480),
                InputEvent.Touch(1, TouchPhase.Up, -1920, 480), InputEvent.Touch(0, TouchPhase.Up, -960, 0),
            ),
            sent,
        )
    }

    /** Drag the handle ten times [by], downwards. */
    private fun slide(by: Dp) {
        compose.onNodeWithContentDescription("Slide the picture").performTouchInput {
            down(center)
            repeat(10) { moveBy(Offset(0f, by.toPx())) }
            up()
        }
        compose.waitForIdle()
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun nothing_done_to_the_side_buttons_reaches_the_pc() {
        compose.mainClock.autoAdvance = false
        val sent = heard {
            compose.mainClock.advanceTimeBy(4_000)
            slide((-20).dp)
            compose.mainClock.advanceTimeBy(4_000)
            compose.onNodeWithContentDescription("Options").performTouchInput { down(center); moveBy(Offset(-300f, 0f)); up() }
            compose.onNodeWithContentDescription("Keyboard").performClick()
        }
        assertEquals(emptyList<InputEvent>(), sent)
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun by_touch_the_picture_does_not_move_away_under_the_finger() {
        full(touch = true, mutableListOf(), fill = true)
        at = 0.5f to 1f
        compose.waitForIdle()
        assertEquals(-25f, box(compose.onNodeWithTag("full picture")).top.value, 1f)
    }

    // 32:9, so there is something to slide sideways: 1422 wide.
    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun right_to_left_phones_do_not_mirror_the_picture() {
        val sent = mutableListOf<InputEvent>()
        full(touch = false, sent, fill = true, pointer = 1f to 0.5f, size = 2560 to 720, direction = LayoutDirection.Rtl)
        fun picture() = box(compose.onNodeWithTag("full picture"))
        assertEquals(800f, picture().right.value, 1f)
        at = 0f to 0.5f
        compose.waitForIdle()
        assertEquals(0f, picture().left.value, 1f)
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun right_to_left_a_touch_lands_on_what_is_under_the_finger() {
        val sent = mutableListOf<InputEvent>()
        full(touch = true, sent, fill = true, pointer = 0f to 0.5f, size = 2560 to 720, direction = LayoutDirection.Rtl)
        compose.onNodeWithContentDescription("Slide the picture").performTouchInput {
            down(center)
            repeat(10) { moveBy(Offset(-100.dp.toPx(), 0f)) }
            up()
        }
        compose.onNodeWithTag("full").performTouchInput { down(Offset(width / 2f, height / 2f)); up() }
        compose.waitForIdle()
        // At its right edge: 400 dp from it in the middle of the phone.
        assertEquals(-1920 + 1920 * (1 - 400 / 1422.2f), (sent.first() as InputEvent.Touch).x.toFloat(), 3f)
    }

    /** How often anything was composed again, in all windows. */
    private fun composed() = Recomposer.runningRecomposers.value.sumOf { it.changeCount }

    private fun surface(): SurfaceView {
        fun find(view: View): SurfaceView? = view as? SurfaceView
            ?: (view as? ViewGroup)?.let { group -> (0 until group.childCount).firstNotNullOfOrNull { find(group.getChildAt(it)) } }
        return WindowInspector.getGlobalWindowViews().firstNotNullOf(::find)
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun a_moving_pointer_composes_nothing_and_the_surface_stays() {
        full(touch = false, mutableListOf(), fill = true, pointer = 0.5f to 0.5f)
        compose.waitForIdle()
        val (before, surface) = composed() to surface()
        for (step in 0..60) {
            at = 0.5f to step / 60f
            compose.waitForIdle()
        }
        assertEquals(-50f, box(compose.onNodeWithTag("full picture")).top.value, 1f)
        assertEquals(before, composed())
        assertFalse(surface.isLayoutRequested)
        assertSame(surface, surface())
    }

    /** With Fit all of the picture is there: the pointer has no say in where. */
    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun only_fill_places_the_picture_by_the_pointer() {
        var fill by mutableStateOf(false)
        var reads = 0
        at = 0.5f to 0.5f
        val pane = PaneUi(ScreenUi(ScreenPhase.Showing, ScreenInfo(listOf(main), 0, 1280, 720)), Quality.WIFI)
        compose.setContent {
            TetherTheme(dark = true) {
                FullScreenContent(pane, false, { _, _ -> }, FullActions(), fill = fill, pointer = {
                    reads++
                    at
                })
            }
        }
        // The arrow is drawn from it as well, in both.
        fun readsOfTenMoves(): Int {
            compose.waitForIdle()
            val before = reads
            for (step in 1..10) {
                at = 0.5f to step / 10f
                compose.waitForIdle()
            }
            return reads - before
        }
        val fit = readsOfTenMoves()
        fill = true
        assertEquals(fit + 10, readsOfTenMoves())
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun the_buttons_do_not_fade_under_a_finger() {
        compose.mainClock.autoAdvance = false
        full(touch = true, mutableListOf(), fill = true)
        fun faded() = compose.onNodeWithTag("side buttons").fetchSemanticsNode().config[Faded]
        compose.mainClock.advanceTimeBy(3_500)
        assertTrue(faded())
        val handle = compose.onNodeWithContentDescription("Slide the picture")
        handle.performTouchInput { down(center) }
        compose.mainClock.advanceTimeBy(5_000)
        assertFalse(faded())
        handle.performTouchInput { up() }
        compose.mainClock.advanceTimeBy(2_500)
        assertFalse(faded())
        compose.mainClock.advanceTimeBy(1_000)
        assertTrue(faded())
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun the_buttons_do_not_fade_for_a_screen_reader() {
        compose.mainClock.autoAdvance = false
        val reader = shadowOf(RuntimeEnvironment.getApplication().getSystemService(AccessibilityManager::class.java))
        full(touch = false, mutableListOf(), fill = true)
        fun faded() = compose.onNodeWithTag("side buttons").fetchSemanticsNode().config[Faded]
        compose.mainClock.advanceTimeBy(3_500)
        assertTrue(faded())
        // Turned on meanwhile.
        reader.setTouchExplorationEnabled(true)
        compose.waitForIdle()
        compose.mainClock.advanceTimeBy(5_000)
        assertFalse(faded())
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun the_buttons_do_not_fade_while_there_is_no_picture() {
        compose.mainClock.autoAdvance = false
        full(touch = false, mutableListOf(), fill = true, phase = ScreenPhase.Lost)
        compose.mainClock.advanceTimeBy(5_000)
        assertFalse(compose.onNodeWithTag("side buttons").fetchSemanticsNode().config[Faded])
    }

    // The room above the phone's keyboard.
    @Test
    @Config(qualifiers = "w800dp-h150dp-land-xhdpi")
    fun while_typing_the_handle_is_still_there_to_slide_with() {
        full(touch = true, mutableListOf(), fill = true)
        val handle = box(compose.onNodeWithContentDescription("Slide the picture"))
        assertEquals(48f, (handle.bottom - handle.top).value, 0.5f)
        assertTrue(handle.bottom <= 150.dp)
        slide(30.dp)
        assertEquals(0f, box(compose.onNodeWithTag("full picture")).top.value, 1f)
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun the_keyboard_opens_and_closes_and_the_picture_is_where_it_was() {
        full(touch = true, mutableListOf(), fill = true)
        slide(20.dp)
        fun top() = box(compose.onNodeWithTag("full picture")).top.value
        assertEquals(0f, top(), 1f)
        high = 150.dp
        compose.waitForIdle()
        // What was in the middle, 200 from its top, is so still.
        assertEquals(75f - 200, top(), 1f)
        high = 400.dp
        compose.waitForIdle()
        assertEquals(0f, top(), 1f)
    }

    private val three = listOf(
        main.copy(name = "Main screen"), main.copy(id = 1, name = "Screen 2", x = 0), main.copy(id = 2, name = "Screen 3", x = 1920),
    )

    @Test
    @Config(qualifiers = "w800dp-h360dp-land-xhdpi")
    fun with_large_text_everything_in_the_menu_can_be_scrolled_to() {
        val asked = mutableListOf<String>()
        full(
            touch = false, mutableListOf(),
            FullActions(
                touchMode = { asked += "touch" }, fill = { asked += "fill" }, screen = { asked += "screen $it" },
                exit = { asked += "exit" },
            ),
            fill = true, screens = three + main.copy(id = 3, name = "Screen 4", x = 3840), text = 2f, menuAtFirst = true,
        )
        for (each in listOf("Touch", "Fit", "Main screen", "Screen 4", "Preview settings", "Exit full screen")) {
            val node = compose.onNodeWithText(each)
            node.performScrollTo()
            assertTrue(each, read(each))
            assertTrue(each, box(node).top >= 10.dp && box(node).bottom <= 350.dp)
            if (each != "Preview settings") node.performClick()
        }
        assertEquals(listOf("touch", "fill", "screen 0", "screen 3", "exit"), asked)
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun without_a_picture_the_menu_still_offers_every_screen() {
        val asked = mutableListOf<Int>()
        full(
            touch = false, mutableListOf(), FullActions(screen = { asked += it }),
            screens = three.take(2), phase = ScreenPhase.NoPicture, menuAtFirst = true,
        )
        compose.onNodeWithText("Main screen").performScrollTo().assertIsSelected().performClick()
        compose.onNodeWithText("Screen 2").performScrollTo().performClick()
        assertEquals(listOf(0, 1), asked)
    }

    @Test
    fun with_one_screen_the_menu_has_none_to_choose() {
        full(touch = false, mutableListOf(), menuAtFirst = true)
        compose.onNodeWithText("Screen").assertDoesNotExist()
        compose.onNodeWithText("Screen 1").assertDoesNotExist()
    }

    @Test
    fun full_screen_shows_another_screen_and_leaves_one_that_cannot_be_shown() {
        val port = TwoScreensPort()
        val tools = slow(port)
        tools.prefs.fill = false
        var chosen by mutableStateOf<Int?>(null)
        compose.setContent {
            TetherTheme(dark = true) { ScreenPreview(tools, true, chosen = chosen, choose = { chosen = it }) }
        }
        compose.waitUntil(10_000) { compose.onAllNodesWithContentDescription("Full screen").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithContentDescription("Full screen").performClick()
        compose.onNodeWithContentDescription("Options").performClick()
        // The one already shown: nothing starts again.
        compose.onNodeWithText("Screen 1").performScrollTo().performClick()
        compose.waitForIdle()
        assertNull(chosen)
        port.refuse = ScreenPhase.NoPicture
        compose.onNodeWithText("Screen 2").performScrollTo().performClick()
        compose.waitUntil(10_000) { there("The PC couldn't make a picture of its screen. Tap to try again.") }
        compose.onNodeWithText("Screen 2").performScrollTo().assertIsSelected()
        port.refuse = null
        compose.onNodeWithText("Screen 1").performScrollTo().performClick()
        compose.waitUntil(10_000) { port.asked.size == 3 }
        assertEquals(listOf("null", "1", "0"), port.asked.map(::screenIn))
        compose.onNodeWithText("Fill").performScrollTo().performClick()
        compose.onNodeWithText("Fill").assertIsSelected()
        assertTrue(tools.prefs.fill)
    }

    @Test
    fun the_pointer_composes_nothing_all_the_way_from_the_pcs_messages() {
        val port = TwoScreensPort()
        val tools = slow(port)
        tools.prefs.fill = true
        tools.prefs.touch = false
        compose.setContent { TetherTheme(dark = true) { ScreenPreview(tools, true) } }
        compose.waitUntil(10_000) { compose.onAllNodesWithContentDescription("Full screen").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithContentDescription("Full screen").performClick()
        // With the menu open nothing fades meanwhile, and it is seen to stay as it is too.
        compose.onNodeWithContentDescription("Options").performClick()
        // The phone is upright here, so the picture is much wider than it.
        fun picture() = box(compose.onNodeWithTag("full picture"))
        port.packets += bytes(8, 0, 0, 128, 0)
        compose.waitUntil(10_000) { picture().left.value > -1f }
        compose.waitForIdle()
        val before = composed()
        port.packets += bytes(8, 255, 255, 128, 0)
        compose.waitUntil(10_000) { picture().right.value < 413f }
        compose.waitForIdle()
        assertEquals(before, composed())
    }

    @Test
    fun a_tap_on_the_screen_the_pc_fell_back_to_does_not_start_the_picture_again() {
        // This PC shows its first screen whatever it is asked for, as if the other were unplugged.
        val port = TwoScreensPort()
        picking(port)
        compose.onNodeWithText("Screen 2").performClick()
        closed()
        compose.waitUntil(10_000) { port.asked.size == 2 }
        open("Screen 1")
        compose.onNode(hasText("Screen 1") and isSelected()).performClick()
        closed()
        compose.onNodeWithContentDescription("Full screen").performClick()
        compose.onNodeWithContentDescription("Options").performClick()
        compose.onNodeWithText("Screen 1").performScrollTo().assertIsSelected().performClick()
        compose.waitForIdle()
        assertEquals(listOf(1), picks)
        assertEquals(2, port.asked.size)
    }

    private var touching by mutableStateOf(true)
    private var filling by mutableStateOf(true)
    private var shows by mutableStateOf(PaneUi(ScreenUi(), Quality.WIFI))

    /** A full screen whose choices change while it is there. */
    private fun changing(sent: MutableList<InputEvent> = mutableListOf()) = compose.setContent {
        TetherTheme(dark = true) {
            FullScreenContent(shows, touching, { _, _ -> }, FullActions(send = { sent += it }), fill = filling, pointer = { at })
        }
    }

    private fun pane(screen: PcScreen, phase: ScreenPhase, size: Pair<Int, Int>?) = PaneUi(
        ScreenUi(phase, size?.let { ScreenInfo(listOf(screen), screen.id, it.first, it.second) }), Quality.WIFI,
        screens = listOf(screen), shown = screen,
    )

    /** Slid by hand, [screen] is where it was after the picture was away and came back in other [sizes]. */
    private fun keeps(screen: PcScreen, vararg sizes: Pair<Int, Int>) {
        shows = pane(screen, ScreenPhase.Showing, sizes[0])
        changing()
        slide(20.dp)
        val slid = box(compose.onNodeWithTag("full picture"))
        assertEquals(0f, slid.top.value, 1f)
        at = 0.5f to 1f
        for (size in sizes.drop(1)) {
            for ((phase, of) in listOf(ScreenPhase.Connecting to null, ScreenPhase.Connecting to size, ScreenPhase.Showing to size)) {
                shows = pane(screen, phase, of)
                compose.waitForIdle()
                val now = box(compose.onNodeWithTag("full picture"))
                assertEquals("$phase $of", slid.top.value, now.top.value, 1f)
                assertEquals("$phase $of", slid.bottom.value, now.bottom.value, 1f)
            }
        }
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun a_slid_picture_that_comes_back_is_where_it_was() =
        keeps(main.copy(height = 1200), 1152 to 720, 1152 to 720, 864 to 540)

    // The PC sends even numbers only, so the shape is a little different each time.
    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun a_slid_picture_of_an_odd_shape_is_where_it_was_too() =
        keeps(main.copy(width = 1366, height = 768), 1280 to 720, 960 to 540, 1366 to 768)

    /** Nothing but what [act] does happens to a finger that is down; it is lifted after that. */
    private fun whileDown(down: () -> Unit, act: () -> Unit) {
        touching = true
        filling = true
        shows = pane(main, ScreenPhase.Showing, 1280 to 720)
        compose.waitForIdle()
        down()
        compose.waitForIdle()
        act()
        compose.waitForIdle()
        compose.onNodeWithTag("full").performTouchInput { moveBy(Offset(10f, 10f)) }
        compose.onNodeWithTag("full").performTouchInput { up() }
        compose.waitForIdle()
    }

    private val other = main.copy(id = 1, name = "Screen 2", x = 0)

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun a_finger_on_the_pc_is_lifted_once_whatever_is_chosen_meanwhile() {
        val sent = mutableListOf<InputEvent>()
        changing(sent)
        val choices = mapOf(
            "touchpad" to { touching = false },
            "fit" to { filling = false },
            "no picture" to { shows = pane(other, ScreenPhase.Connecting, null) },
            "screen" to { shows = pane(other, ScreenPhase.Showing, 1280 to 720) },
        )
        for ((name, choose) in choices) {
            sent.clear()
            whileDown({ compose.onNodeWithTag("full").performTouchInput { down(center) } }, choose)
            val phases = sent.map { (it as InputEvent.Touch).phase }
            assertEquals(name, TouchPhase.Down, phases.first())
            assertEquals(name, TouchPhase.Up, phases.last())
            assertEquals(name, 2, phases.count { it != TouchPhase.Move })
        }
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun a_drag_on_the_touchpad_lets_go_once_whatever_is_chosen_meanwhile() {
        val sent = mutableListOf<InputEvent>()
        changing(sent)
        val choices = mapOf(
            "touch" to { touching = true },
            "fit" to { filling = false },
            "no picture" to { shows = pane(other, ScreenPhase.Connecting, null) },
            "screen" to { shows = pane(other, ScreenPhase.Showing, 1280 to 720) },
        )
        for ((name, choose) in choices) {
            sent.clear()
            whileDown({
                touching = false
                compose.waitForIdle()
                compose.onNodeWithTag("full").performTouchInput {
                    down(center)
                    up()
                    advanceEventTime(50)
                    down(center)
                    moveBy(Offset(60f, 0f))
                }
            }, choose)
            val left = sent.filter { it !is InputEvent.Move }
            assertEquals(name, listOf(InputEvent.Button(MouseButton.Left, true), InputEvent.Button(MouseButton.Left, false)), left)
            // Nothing is touched by a finger that came down as one on the touchpad.
            assertTrue(name, sent.none { it is InputEvent.Touch })
        }
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun the_buttons_fade_again_after_the_handle_went_from_under_a_finger() {
        compose.mainClock.autoAdvance = false
        shows = pane(main, ScreenPhase.Showing, 1280 to 720)
        changing()
        compose.mainClock.advanceTimeBy(1_000)
        compose.onNodeWithContentDescription("Slide the picture").performTouchInput { down(center) }
        compose.mainClock.advanceTimeBy(5_000)
        assertFalse(faded())
        touching = false
        compose.waitForIdle()
        compose.mainClock.advanceTimeBy(1_000)
        compose.onNodeWithContentDescription("Slide the picture").assertDoesNotExist()
        compose.mainClock.advanceTimeBy(3_500)
        assertTrue(faded())
    }

    @Test
    @Config(qualifiers = "w800dp-h400dp-land-xhdpi")
    fun the_buttons_do_not_fade_under_one_finger_when_another_leaves() {
        compose.mainClock.autoAdvance = false
        shows = pane(main, ScreenPhase.Showing, 1280 to 720)
        changing()
        compose.mainClock.advanceTimeBy(1_000)
        fun middle(name: String) = compose.onNodeWithContentDescription(name).fetchSemanticsNode().boundsInRoot.center
        val (handle, keyboard) = middle("Slide the picture") to middle("Keyboard")
        val all = compose.onNodeWithTag("full")
        all.performTouchInput {
            down(0, handle)
            down(1, keyboard)
            up(1)
        }
        compose.mainClock.advanceTimeBy(5_000)
        assertFalse(faded())
        all.performTouchInput { up(0) }
        compose.waitForIdle()
        compose.mainClock.advanceTimeBy(3_500)
        assertTrue(faded())
    }

    private fun faded() = compose.onNodeWithTag("side buttons").fetchSemanticsNode().config[Faded]

    @Test
    fun a_waiting_move_of_a_finger_is_replaced_and_fingers_are_lifted_at_the_end() {
        val queue = InputQueue()
        fun at(id: Int, phase: TouchPhase, x: Int) = InputEvent.Touch(id, phase, x, 0)
        queue.add(at(0, TouchPhase.Down, 1))
        queue.add(at(0, TouchPhase.Move, 2))
        queue.add(at(1, TouchPhase.Down, 9))
        queue.add(at(0, TouchPhase.Move, 3))
        queue.add(at(0, TouchPhase.Up, 3))
        queue.add(at(0, TouchPhase.Down, 4))
        queue.add(at(0, TouchPhase.Move, 5))
        assertEquals(
            listOf(
                at(0, TouchPhase.Down, 1), at(0, TouchPhase.Move, 3), at(1, TouchPhase.Down, 9),
                at(0, TouchPhase.Up, 3), at(0, TouchPhase.Down, 4), at(0, TouchPhase.Move, 5),
            ),
            queue.take(),
        )
        assertEquals(
            """[{"do":"touch","id":0,"phase":"down","x":-1,"y":2}]""",
            listOf(InputEvent.Touch(0, TouchPhase.Down, -1, 2)).toJson(),
        )
    }
}
