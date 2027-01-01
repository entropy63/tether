package app.tether.phone

import android.graphics.Bitmap
import android.graphics.Color
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Recomposer
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.pinch
import androidx.compose.ui.unit.dp
import app.tether.phone.input.InputPort
import app.tether.phone.input.InputSession
import app.tether.phone.link.Answer
import app.tether.phone.link.Blocked
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Phase
import app.tether.phone.screen.PcScreen
import app.tether.phone.screen.Quality
import app.tether.phone.screen.ScreenInfo
import app.tether.phone.screen.ScreenOpened
import app.tether.phone.screen.ScreenPhase
import app.tether.phone.screen.ScreenPort
import app.tether.phone.screen.ScreenPrefs
import app.tether.phone.screen.ScreenSession
import app.tether.phone.screen.ScreenUi
import app.tether.phone.ui.keys.KeysTab
import app.tether.phone.ui.screen.PaneUi
import app.tether.phone.ui.screen.ScreenPane
import app.tether.phone.ui.screen.ScreenTools
import app.tether.phone.ui.theme.TetherTheme
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue

/** A PC with two screens. Its picture stands still until something is put in [packets]. */
private class ZoomPort : ScreenPort {
    val asked = CopyOnWriteArrayList<String>()
    val packets = LinkedBlockingQueue<ByteArray>()
    @Volatile var size = 1280 to 720

    override fun open(ask: String): ScreenOpened {
        asked += ask
        val screens = listOf(
            PcScreen(0, "Screen 1", true, 0, 0, 1920, 1080), PcScreen(1, "Screen 2", false, 1920, 0, 1920, 1080),
        )
        packets.clear()
        packets += byteArrayOf(3, 0)
        return ScreenOpened.Ok(1, ScreenInfo(screens, if ("\"screen\":1" in ask) 1 else 0, size.first, size.second))
    }

    override fun next(handle: Long): ByteArray = packets.take()
    override fun wantKey(handle: Long) = Unit
    override fun cut(handle: Long) { packets += ByteArray(0) }
}

/** What reached the PC of the fingers on the phone. */
private class ZoomHeard : InputPort {
    val messages = CopyOnWriteArrayList<String>()
    override fun open(): Answer<Long> = Answer.Ok(1)
    override fun send(handle: Long, events: String): Answer<Blocked?> = Answer.Ok(null).also { messages += events }
    override fun close(handle: Long) = Unit
}

/** Two fingers on the small preview enlarge it, on the phone only. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w384dp-h824dp-xhdpi")
class PreviewZoomTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val preview get() = compose.onNodeWithTag("preview")
    private val label = hasContentDescription("Show the whole screen", substring = true)

    /** The PC's pointer. */
    private var at by mutableStateOf<Pair<Float, Float>?>(null)
    private var phase by mutableStateOf(ScreenPhase.Showing)
    private var size by mutableStateOf(1280 to 720)
    private var screen by mutableStateOf(0)
    private var wide by mutableStateOf(384.dp)
    private val surfaces = mutableListOf<Boolean>()

    private fun pane() {
        compose.setContent {
            TetherTheme(dark = true) {
                Column(Modifier.width(wide)) {
                    val screens = (0..1).map { PcScreen(it, "Screen ${it + 1}", it == 0, width = 1920, height = 1080) }
                    val info = ScreenInfo(screens, screen, size.first, size.second).takeIf { phase == ScreenPhase.Showing }
                    ScreenPane(
                        PaneUi(ScreenUi(phase, info), Quality.WIFI, screens = screens, shown = screens[screen]),
                        { _, here -> surfaces += here }, {}, {}, pointer = { at },
                    )
                }
            }
        }
        compose.waitForIdle()
    }

    /** Fingers around [middle], a share of the preview, so many times as far apart at the end. */
    private fun pinch(times: Float, middle: Offset = Offset(0.5f, 0.5f), tag: String = "preview") {
        compose.onNodeWithTag(tag).performTouchInput {
            val here = Offset(middle.x * width, middle.y * height)
            val (from, to) = if (times > 1) 40f to 40f * times else 40f / times to 40f
            pinch(here - Offset(from, 0f), here - Offset(to, 0f), here + Offset(from, 0f), here + Offset(to, 0f))
        }
        compose.waitForIdle()
    }

    /** One finger over so much of the preview. The first bit of the way only makes it a move. */
    private fun drag(x: Float, y: Float) {
        preview.performTouchInput {
            down(center)
            repeat(20) { moveBy(Offset(x * width / 20, y * height / 20)) }
            up()
        }
        compose.waitForIdle()
    }

    /** Where the whole picture is, in shares of its box: 0, 0, 1, 1 when it is not enlarged. */
    private fun picture(): Rect {
        val inside = compose.onNodeWithTag("enlarged").fetchSemanticsNode().layoutInfo.coordinates
        val (from, to) = inside.localToRoot(Offset.Zero) to
            inside.localToRoot(Offset(inside.size.width.toFloat(), inside.size.height.toFloat()))
        val box = preview.fetchSemanticsNode().boundsInRoot
        fun share(at: Offset) = Offset((at.x - box.left) / box.width, (at.y - box.top) / box.height)
        return Rect(share(from), share(to))
    }

    private fun same(expected: Rect, now: Rect, within: Float = 0.002f) {
        for ((a, b) in listOf(expected.left to now.left, expected.top to now.top, expected.right to now.right, expected.bottom to now.bottom)) {
            assertEquals("$now", a, b, within)
        }
    }

    private val whole = Rect(0f, 0f, 1f, 1f)

    private fun covers() = picture().let { assertTrue("$it", it.left <= 0.001f && it.top <= 0.001f && it.right >= 0.999f && it.bottom >= 0.999f) }

    private fun isWhole() {
        same(whole, picture())
        compose.onNode(label).assertDoesNotExist()
    }

    @Test
    fun two_fingers_enlarge_the_picture_around_them_and_make_it_small_again() {
        pane()
        isWhole()
        pinch(2f)
        same(Rect(-0.5f, -0.5f, 1.5f, 1.5f), picture())
        compose.onNodeWithText("2.0×").assertExists()
        pinch(0.5f)
        isWhole()
        // Near a corner: what is there stays there.
        pinch(2f, Offset(0.75f, 0.25f))
        same(Rect(-0.75f, -0.25f, 1.25f, 1.75f), picture())
        covers()
    }

    @Test
    fun it_goes_no_further_than_five_times_and_never_below_the_whole() {
        pane()
        repeat(3) { pinch(3f) }
        assertEquals(5f, picture().width, 0.001f)
        compose.onNodeWithText("5.0×").assertExists()
        repeat(4) { pinch(0.3f, Offset(0.6f, 0.4f)) }
        isWhole()
    }

    @Test
    fun two_fingers_move_it_as_they_enlarge_it() {
        pane()
        preview.performTouchInput {
            val (a, b) = Offset(width * 0.4f, height * 0.5f) to Offset(width * 0.6f, height * 0.5f)
            // Twice as far apart, and a tenth of the way to the right and down.
            pinch(a, Offset(width * 0.4f, height * 0.6f), b, Offset(width * 0.8f, height * 0.6f))
        }
        compose.waitForIdle()
        same(Rect(-0.4f, -0.4f, 1.6f, 1.6f), picture())
    }

    @Test
    fun so_little_that_it_would_say_one_is_whole_again() {
        pane()
        pinch(1.04f)
        isWhole()
    }

    @Test
    fun one_finger_moves_what_is_enlarged_up_to_its_edges() {
        pane()
        pinch(2f)
        drag(0.2f, -0.2f)
        val now = picture()
        // Less what makes it a move.
        assertEquals(-0.3f, now.left, 0.04f)
        assertEquals(-0.7f, now.top, 0.06f)
        assertEquals(2f, now.width, 0.001f)
        drag(2f, 2f)
        same(Rect(0f, 0f, 2f, 2f), picture())
        drag(-3f, -3f)
        same(Rect(-1f, -1f, 1f, 1f), picture())
    }

    @Test
    fun one_finger_on_the_whole_picture_does_nothing() {
        pane()
        drag(0.3f, 0.3f)
        preview.performTouchInput { click() }
        compose.waitForIdle()
        isWhole()
    }

    @Test
    fun the_label_is_in_the_upper_left_corner_and_brings_the_whole_picture_back() {
        pane()
        pinch(2.4f)
        val node = compose.onNodeWithContentDescription("Zoom 2.4 times. Show the whole screen")
        val (it, box) = node.getUnclippedBoundsInRoot() to preview.getUnclippedBoundsInRoot()
        assertEquals(box.left, it.left)
        assertEquals(box.top, it.top)
        assertTrue("$it", it.right - it.left >= 48.dp && it.bottom - it.top >= 48.dp)
        compose.onNodeWithText("2.4×").assertExists()
        node.performClick()
        compose.waitForIdle()
        isWhole()
    }

    @Test
    fun an_unsteady_tap_on_the_label_is_still_a_tap() {
        pane()
        pinch(3f)
        compose.onNode(label).performTouchInput {
            down(center)
            moveBy(Offset(2f, 1f))
            moveBy(Offset(-1f, 2f))
            up()
        }
        compose.waitForIdle()
        isWhole()
    }

    @Test
    fun a_finger_that_moves_the_picture_from_the_label_on_does_not_press_it() {
        pane()
        pinch(3f)
        compose.onNode(label).performTouchInput {
            down(center)
            repeat(10) { moveBy(Offset(1f, 6f)) }
            repeat(10) { moveBy(Offset(-1f, -6f)) }
            up()
        }
        compose.waitForIdle()
        assertEquals(3f, picture().width, 0.01f)
    }

    @Test
    fun a_screen_reader_reads_and_presses_the_label() {
        pane()
        pinch(2.4f)
        val node = compose.onNode(label)
        val said = node.fetchSemanticsNode().config
        assertEquals(listOf("Zoom 2.4 times. Show the whole screen"), said[SemanticsProperties.ContentDescription])
        assertEquals(Role.Button, said[SemanticsProperties.Role])
        node.performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        isWhole()
    }

    @Test
    fun the_view_goes_along_with_the_pointer_and_no_further() {
        at = 0.5f to 0.5f
        pane()
        pinch(2f)
        val middle = picture()
        at = 0.6f to 0.4f
        compose.waitForIdle()
        same(middle, picture())
        at = 0.7f to 0.4f
        compose.waitForIdle()
        // 0.7 is 12 % of the box from its edge.
        same(Rect(-0.52f, -0.5f, 1.48f, 1.5f), picture())
        at = 1f to 1f
        compose.waitForIdle()
        same(Rect(-1f, -1f, 1f, 1f), picture())
        // No pointer: it stays.
        at = null
        compose.waitForIdle()
        same(Rect(-1f, -1f, 1f, 1f), picture())
        at = 0f to 0f
        compose.waitForIdle()
        same(Rect(0f, 0f, 2f, 2f), picture())
    }

    @Test
    fun the_pointer_does_not_move_the_whole_picture() {
        at = 0.5f to 0.5f
        pane()
        at = 1f to 1f
        compose.waitForIdle()
        isWhole()
    }

    @Test
    fun a_finger_has_the_say_until_the_pointer_moves_after_it() {
        at = 0.9f to 0.9f
        pane()
        pinch(2f)
        // Where it is does not matter while it does not move.
        same(Rect(-0.5f, -0.5f, 1.5f, 1.5f), picture())
        preview.performTouchInput {
            down(center)
            repeat(20) { moveBy(Offset(width / 10f, height / 10f)) }
        }
        compose.waitForIdle()
        same(Rect(0f, 0f, 2f, 2f), picture())
        at = 0.95f to 0.95f
        compose.waitForIdle()
        same(Rect(0f, 0f, 2f, 2f), picture())
        preview.performTouchInput { up() }
        compose.waitForIdle()
        same(Rect(0f, 0f, 2f, 2f), picture())
        at = 0.96f to 0.95f
        compose.waitForIdle()
        same(Rect(-1f, -1f, 1f, 1f), picture())
    }

    /** The arrow as it is drawn: its tip, in pixels of the preview, and how high it is. */
    private fun arrow(): Triple<Int, Int, Int> {
        val seen = preview.captureToImage().asAndroidBitmap().copy(Bitmap.Config.ARGB_8888, false)
        // Right of the label, whose words are white as well.
        val white = (0 until seen.height).flatMap { y -> (140 until seen.width).map { it to y } }.filter { (x, y) ->
            val color = seen.getPixel(x, y)
            Color.alpha(color) == 255 && Color.luminance(color) > 0.7f
        }
        return Triple(white.first().first, white.first().second, white.last().second - white.first().second)
    }

    @Test
    fun the_arrow_is_at_its_place_in_the_enlarged_picture_and_no_larger() {
        at = 0.5f to 0.5f
        pane()
        val (_, _, high) = arrow()
        pinch(2f)
        at = 0.6f to 0.45f
        compose.waitForIdle()
        val box = preview.fetchSemanticsNode().size
        val (x, y, now) = arrow()
        // It shows 0.25 to 0.75 of the picture.
        assertEquals(0.7f, x / box.width.toFloat(), 0.01f)
        assertEquals(0.4f, y / box.height.toFloat(), 0.015f)
        assertEquals(high.toFloat(), now.toFloat(), 1f)
    }

    /** How often anything was composed again. */
    private fun composed() = Recomposer.runningRecomposers.value.sumOf { it.changeCount }

    @Test
    fun neither_the_pointer_nor_a_finger_that_moves_it_composes_anything() {
        at = 0.5f to 0.5f
        pane()
        pinch(3f)
        val before = composed()
        for (step in 0..30) {
            at = step / 30f to 0.5f
            compose.waitForIdle()
        }
        assertEquals(-2f, picture().left, 0.01f)
        drag(0.4f, 0.1f)
        assertNotEquals(-2f, picture().left, 0.1f)
        assertEquals(before, composed())
    }

    private fun surface(view: View = compose.activity.window.decorView): SurfaceView? = view as? SurfaceView
        ?: (view as? ViewGroup)?.let { group -> (0 until group.childCount).firstNotNullOfOrNull { surface(group.getChildAt(it)) } }

    /**
     * Android makes a surface anew, or gives it new buffers, when its view comes, goes, hides or
     * changes its size (SurfaceView.updateSurface). Here no surface is real: it is the view
     * that is looked at.
     */
    @Test
    fun the_surface_keeps_its_view_and_its_size_through_all_of_it() {
        pane()
        val surface = surface()!!
        val sizes = mutableSetOf(surface.width to surface.height)
        val gone = mutableListOf<String>()
        surface.addOnLayoutChangeListener { _, left, top, right, bottom, _, _, _, _ -> sizes += right - left to bottom - top }
        surface.addOnAttachStateChangeListener(object : View.OnAttachStateChangeListener {
            override fun onViewAttachedToWindow(v: View) { gone += "came" }
            override fun onViewDetachedFromWindow(v: View) { gone += "went" }
        })
        val told = surfaces.toList()
        pinch(4f, Offset(0.3f, 0.6f))
        drag(0.5f, -0.4f)
        at = 0.1f to 0.9f
        pinch(0.6f)
        compose.onNode(label).performClick()
        compose.waitForIdle()
        isWhole()
        assertSame(surface, surface())
        assertEquals(1, sizes.size)
        assertEquals(emptyList<String>(), gone)
        assertEquals(View.VISIBLE, surface.visibility)
        assertFalse(surface.isLayoutRequested)
        assertEquals(told, surfaces)
    }

    @Test
    fun a_preview_of_another_size_shows_the_same_part() {
        pane()
        pinch(3f, Offset(0.8f, 0.2f))
        val before = picture()
        wide = 240.dp
        compose.waitForIdle()
        same(before, picture())
    }

    @Test
    fun an_upright_screen_is_enlarged_in_its_own_shape() {
        size = 720 to 1280
        pane()
        pinch(2.5f, Offset(0.5f, 0.9f))
        same(Rect(-0.75f, -1.35f, 1.75f, 1.15f), picture())
    }

    @Test
    fun another_screen_or_shape_begins_whole_and_the_same_one_does_not() {
        pane()
        pinch(3f)
        val before = picture()
        // The picture starts again: the words are there, not the label.
        phase = ScreenPhase.Connecting
        compose.waitForIdle()
        compose.onNode(label).assertDoesNotExist()
        phase = ScreenPhase.Showing
        compose.waitForIdle()
        same(before, picture())
        // In another resolution, a pixel off in its shape.
        size = 962 to 540
        compose.waitForIdle()
        same(before, picture())
        size = 1152 to 720
        compose.waitForIdle()
        isWhole()
        pinch(3f)
        screen = 1
        compose.waitForIdle()
        isWhole()
    }

    @Test
    fun without_a_picture_nothing_is_enlarged() {
        phase = ScreenPhase.Connecting
        pane()
        pinch(3f)
        phase = ScreenPhase.Showing
        compose.waitForIdle()
        isWhole()
    }

    private val port = ZoomPort()
    private val heard = ZoomHeard()
    private var pc by mutableStateOf("My-PC")

    /** The whole page, with a PC that zooms, under a keyboard that can open. */
    private fun page() {
        val prefs = ScreenPrefs(RuntimeEnvironment.getApplication()).apply { on = true; touch = false }
        val tools = ScreenTools(prefs, { false }) { decoder, ask ->
            ScreenSession(port, decoder, ask, CoroutineScope(Dispatchers.IO), Dispatchers.IO)
        }
        compose.setContent {
            TetherTheme(dark = true) {
                Phone {
                    KeysTab(
                        LinkUi(Phase.Online, pc, SampleState.copy(input = true, modifiers = true, middle = true, screen = true)),
                        { InputSession(heard, CoroutineScope(Dispatchers.Unconfined), Dispatchers.Unconfined) { 0L } }, {},
                        screen = tools,
                    )
                }
            }
        }
        shown()
    }

    private fun shown() {
        compose.waitUntil(10_000) { compose.onAllNodesWithText("Connecting…").fetchSemanticsNodes().isEmpty() }
        compose.waitForIdle()
    }

    @Test
    fun the_touchpad_s_pinch_zooms_on_the_pc_and_the_preview_s_only_here() {
        page()
        heard.messages.clear()
        pinch(3f)
        drag(0.2f, 0.2f)
        preview.performTouchInput { click() }
        compose.onNode(label).performClick()
        compose.waitForIdle()
        isWhole()
        pinch(2f)
        assertEquals(emptyList<String>(), heard.messages)
        assertEquals(1, port.asked.size)
        val before = picture()
        pinch(5f, tag = "touchpad")
        val said = heard.messages.joinToString()
        assertTrue(said, "\"ctrl\"" in said && "\"scroll\"" in said)
        same(before, picture())
    }

    @Test
    fun a_finger_on_each_is_one_finger_for_both() {
        page()
        pinch(2f)
        val before = picture()
        heard.messages.clear()
        val from = preview.fetchSemanticsNode().boundsInRoot.center
        val pad = compose.onNodeWithTag("touchpad").fetchSemanticsNode().boundsInRoot.center
        compose.onNodeWithTag("title").performTouchInput {
            val here = compose.onNodeWithTag("title").fetchSemanticsNode().boundsInRoot.topLeft
            down(0, from - here)
            down(1, pad - here)
            repeat(10) {
                updatePointerBy(0, Offset(0f, 8f))
                updatePointerBy(1, Offset(12f, 0f))
                move()
            }
            up(0)
            up(1)
        }
        compose.waitForIdle()
        val said = heard.messages.joinToString()
        assertTrue(said, "\"move\"" in said && "\"scroll\"" !in said && "\"ctrl\"" !in said)
        val now = picture()
        assertEquals(2f, now.width, 0.001f)
        assertTrue("$now", now.top > before.top + 0.1f && now.left > before.left - 0.001f && now.left < before.left + 0.001f)
    }

    // Low enough for the keyboard to take some of the picture.
    @Test
    @Config(qualifiers = "w384dp-h700dp-xhdpi")
    fun the_zoom_stays_when_the_keyboard_opens_and_closes() {
        page()
        compose.insets(compose.activity, navigation = 16)
        pinch(3f, Offset(0.7f, 0.3f))
        val (before, wide) = picture() to preview.fetchSemanticsNode().size
        compose.insets(compose.activity, navigation = 16, keyboard = 420)
        compose.onNodeWithContentDescription("Full screen").assertDoesNotExist()
        assertNotEquals(wide, preview.fetchSemanticsNode().size)
        same(before, picture())
        compose.onNode(label).assertExists()
        compose.insets(compose.activity, navigation = 16)
        assertEquals(wide, preview.fetchSemanticsNode().size)
        same(before, picture())
    }

    @Test
    fun it_stays_when_the_preview_connects_again_to_the_same_screen() {
        page()
        pinch(3f)
        val before = picture()
        port.packets += byteArrayOf(5, 'f'.code.toByte())
        val lost = "The PC couldn't make a picture of its screen. Tap to try again."
        compose.waitUntil(10_000) { compose.onAllNodesWithText(lost).fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText(lost).performClick()
        compose.waitUntil(10_000) { port.asked.size == 2 }
        shown()
        same(before, picture())
        compose.onNode(label).assertExists()
    }

    @Test
    fun it_begins_whole_with_another_screen_another_pc_and_when_the_preview_was_off() {
        page()
        pinch(3f)
        compose.onNodeWithText("Screen 1").performClick()
        compose.onNodeWithText("Screen 2").performClick()
        compose.waitUntil(10_000) { port.asked.size == 2 }
        shown()
        isWhole()
        pinch(3f)
        compose.onNodeWithContentDescription("Show the PC's screen").performClick()
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Show the PC's screen").performClick()
        compose.waitUntil(10_000) { port.asked.size == 3 }
        shown()
        isWhole()
        pinch(3f)
        pc = "Other-PC"
        compose.waitForIdle()
        shown()
        isWhole()
    }

    @Test
    fun it_is_as_it_was_after_the_full_screen() {
        page()
        pinch(3f)
        val before = picture()
        compose.onNodeWithContentDescription("Full screen").performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("enlarged").assertDoesNotExist()
        compose.onNode(label).assertDoesNotExist()
        compose.onNodeWithContentDescription("Options").performClick()
        compose.onNodeWithText("Exit full screen").performClick()
        compose.waitUntil(10_000) { compose.onAllNodesWithText("Exit full screen").fetchSemanticsNodes().isEmpty() }
        compose.waitForIdle()
        shown()
        same(before, picture())
    }
}
