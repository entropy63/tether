package app.tether.phone

import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import android.view.inputmethod.InputMethodManager
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.MotionDurationScale
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.node.RootForTest
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.ComposeUiTestConfig
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.DpRect
import androidx.compose.ui.unit.LayoutDirection
import app.tether.phone.input.AirClick
import app.tether.phone.input.AirMouse
import app.tether.phone.input.AirMove
import app.tether.phone.input.AirSettings
import app.tether.phone.input.InputEvent
import app.tether.phone.input.Latch
import app.tether.phone.input.MouseButton
import app.tether.phone.input.PadSettings
import app.tether.phone.input.PcKey
import app.tether.phone.input.PcModifier
import app.tether.phone.link.Command
import app.tether.phone.link.ScreenScale
import app.tether.phone.screen.PcScreen
import app.tether.phone.screen.Quality
import app.tether.phone.screen.ScreenInfo
import app.tether.phone.screen.ScreenOpened
import app.tether.phone.screen.ScreenPhase
import app.tether.phone.screen.ScreenPort
import app.tether.phone.screen.ScreenPrefs
import app.tether.phone.screen.ScreenSession
import app.tether.phone.screen.ScreenUi
import app.tether.phone.ui.PhoneKeyboard
import app.tether.phone.ui.keys.AirUi
import app.tether.phone.ui.keys.KeysActions
import app.tether.phone.ui.keys.KeysScreen
import app.tether.phone.ui.keys.KeysUi
import app.tether.phone.ui.keys.PadLayout
import app.tether.phone.ui.keys.PadRow
import app.tether.phone.ui.screen.PaneUi
import app.tether.phone.ui.screen.ScreenPane
import app.tether.phone.ui.screen.ScreenPreview
import app.tether.phone.ui.screen.ScreenTools
import app.tether.phone.ui.theme.TetherTheme
import java.util.concurrent.LinkedBlockingQueue
import kotlin.math.abs
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

private const val HIDE = "Hide keyboard"
private const val STATUS = 30
private const val KEYBOARD = 330

/** Where the last row ends: 8 dp above the keyboard, and the unseen field that is typed into has one. */
private const val ABOVE = 824f - KEYBOARD - 8 - 1

/** "Keys" while the phone's keyboard is open, on an S23 Ultra unless a test says otherwise. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w384dp-h824dp-xhdpi")
class KeysTypingTest {
    /** Android's setting for less movement is a scale of 0. */
    private val motion = object : MotionDurationScale {
        override var scaleFactor = 1f
    }
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>(ComposeUiTestConfig(effectContext = motion))

    private var ui by mutableStateOf(KeysUi("My-PC", enabled = true, modifiers = true, screen = true))
    private var layout by mutableStateOf(PadLayout())
    private var phase by mutableStateOf(ScreenPhase.Showing)
    private var scale by mutableStateOf<ScreenScale?>(ScreenScale(0, 0, 150, 150, listOf(100, 125, 150)))
    private var text by mutableStateOf(1f)
    private var air by mutableStateOf<AirUi?>(null)
    private var started = 0
    private val run = mutableListOf<Command>()
    private val sent = mutableListOf<InputEvent>()

    private fun show(direction: LayoutDirection = LayoutDirection.Ltr) {
        compose.setContent {
            CompositionLocalProvider(
                LocalLayoutDirection provides direction,
                LocalDensity provides Density(LocalDensity.current.density, text),
            ) {
                TetherTheme(dark = true) {
                    Phone {
                        KeysScreen(
                            ui, { sent += it }, settings = PadSettings(layout), actions = KeysActions(), air = air,
                            preview = { inline ->
                                val screens = listOf(PcScreen(0, "Main screen", true), PcScreen(1, "Screen 2", false))
                                val info = ScreenInfo(screens, 0, 1280, 720).takeIf { phase == ScreenPhase.Showing }
                                val pane = PaneUi(ScreenUi(phase, info), Quality.WIFI, false, scale, screens, screens[0])
                                if (inline) ScreenPane(pane, { _, _ -> }, { started++ }, {}, run = { run += it })
                            },
                        )
                    }
                }
            }
        }
        compose.insets(compose.activity, navigation = 16, status = STATUS)
    }

    private fun keyboard(high: Int = KEYBOARD) =
        compose.insets(compose.activity, navigation = 16, keyboard = high, status = STATUS)

    private fun SemanticsNodeInteraction.bounds() = getUnclippedBoundsInRoot()
    private fun tag(name: String) = compose.onNodeWithTag(name).bounds()
    private fun text(label: String) = compose.onNodeWithText(label).bounds()
    private fun hide() = compose.onNodeWithContentDescription(HIDE)
    private val DpRect.wide get() = (right - left).value
    private val DpRect.high get() = (bottom - top).value
    private fun texts(label: String) = compose.onAllNodesWithText(label).fetchSemanticsNodes().size
    private fun described(label: String) = compose.onAllNodesWithContentDescription(label).fetchSemanticsNodes().size
    private fun without(screen: Boolean = false) { ui = ui.copy(screen = screen) }

    // The picture

    @Test
    fun the_picture_stands_alone_and_is_as_wide_as_the_phone() {
        show()
        keyboard()
        for (label in listOf("Full screen", "Preview settings", "PC display scale", "Screen to show, Main screen")) {
            assertEquals(label, 0, described(label))
        }
        val picture = tag("preview")
        assertEquals(0f, picture.left.value, 0f)
        assertEquals(384f, picture.wide, 0.01f)
        assertEquals(216f, picture.high, 0.5f)
        assertEquals("the band is the picture", picture, tag("preview band"))
        // 824 - 30 - 330 - 14 - 226 - 114
        assertEquals(110f, tag("touchpad").high, 1f)
        assertEquals("the click buttons are last", 0, texts("Left click"))
        assertEquals(ABOVE, text("Esc").bottom.value, 0.5f)
        keyboard(0)
        assertEquals(1, described("Full screen"))
        assertEquals(1, described("Preview settings"))
    }

    @Test
    fun the_click_buttons_come_once_the_area_has_its_160_dp_beside_them() {
        show()
        // The area has 110 with 330.
        keyboard(330 - 115)
        assertEquals(0, texts("Left click"))
        assertEquals(225f, tag("touchpad").high, 1f)
        keyboard(330 - 117)
        assertEquals(1, texts("Left click"))
        assertEquals(161f, tag("touchpad").high, 1f)
        assertEquals(384f, tag("preview").wide, 0.01f)
    }

    @Test
    fun without_the_picture_the_area_has_all_the_room() {
        show()
        without()
        compose.waitForIdle()
        keyboard()
        assertEquals(1, texts("Left click"))
        assertEquals(270f, tag("touchpad").high, 1f)
        assertEquals(STATUS + 6f, tag("touchpad").top.value, 0.5f)
    }

    @Test
    fun a_scale_on_trial_keeps_its_two_buttons_until_it_ends() {
        show()
        keyboard()
        scale = ScreenScale(0, 0, 125, 150, listOf(100, 125, 150), undo = 150)
        compose.waitForIdle()
        assertEquals("there is room for both", 384f, tag("preview").wide, 0.01f)
        assertEquals(0, described("Full screen"))
        val (keep, back) = text("Keep 125%") to text("Back to 150%")
        assertTrue(keep.top >= tag("preview").bottom && keep.bottom <= tag("touchpad").top)
        assertTrue(keep.left.value >= 14 && back.right.value <= 370.5f)
        assertTrue(tag("touchpad").high >= 56f)
        compose.onNodeWithText("Keep 125%").performClick()
        compose.onNodeWithText("Back to 150%").performClick()
        assertEquals(listOf(Command.KeepScale, Command.SetScale(0, 0, 150)), run)
        scale = scale?.copy(undo = null)
        compose.waitForIdle()
        assertEquals(0, texts("Keep 125%") + texts("Back to 150%") + texts("Scale 125%"))
        assertEquals(110f, tag("touchpad").high, 1f)
    }

    @Test
    fun words_that_need_a_tap_take_it() {
        phase = ScreenPhase.SwitchedOff
        show()
        keyboard()
        compose.onNodeWithTag("preview band").performTouchInput { click(Offset(3f, height - 3f)) }
        assertEquals(1, started)
        phase = ScreenPhase.Connecting
        compose.waitForIdle()
        val connecting = tag("preview band")
        phase = ScreenPhase.Showing
        compose.waitForIdle()
        assertEquals(connecting, tag("preview band"))
    }

    // The key that hides the keyboard

    /** It stands at the right end of the row of [label], as high as that. */
    private fun endsTheRowOf(label: String) {
        val (key, row) = hide().bounds() to text(label)
        assertEquals("no bar", 0, texts(HIDE) + texts("Show keyboard"))
        assertEquals(row.top.value, key.top.value, 0.5f)
        assertEquals(row.bottom.value, key.bottom.value, 0.5f)
        assertEquals(370f, key.right.value, 0.5f)
        assertTrue("${key.wide}", key.wide >= 48f)
        assertTrue(row.right < key.left)
    }

    @Test
    fun a_small_key_ends_the_last_row_there_is() {
        show()
        keyboard()
        endsTheRowOf("Delete")
        layout = PadLayout(hidden = setOf(PadRow.Keys))
        compose.waitForIdle()
        endsTheRowOf("Shift")
        layout = PadLayout(hidden = setOf(PadRow.Keys, PadRow.Modifiers))
        compose.waitForIdle()
        endsTheRowOf("Right click")
        keyboard(0)
        assertEquals("nothing of it stays", 0, described(HIDE))
        assertEquals(370f, text("Right click").right.value, 0.5f)
        assertEquals(356f, text("Show keyboard").wide, 0.5f)
        assertEquals(56f, text("Show keyboard").high, 0.5f)
    }

    @Test
    fun with_no_row_at_all_it_is_a_lower_bar() {
        layout = PadLayout(hidden = setOf(PadRow.Keys, PadRow.Modifiers, PadRow.Clicks))
        show()
        keyboard()
        val bar = text(HIDE)
        assertEquals(40f, bar.high, 0.5f)
        assertEquals(356f, bar.wide, 0.5f)
        assertEquals(ABOVE, bar.bottom.value, 0.5f)
    }

    @Test
    fun from_right_to_left_it_is_at_the_right_end_too() {
        show(LayoutDirection.Rtl)
        keyboard()
        val key = hide().bounds()
        assertEquals(370f, key.right.value, 0.5f)
        assertTrue(text("Start").right < key.left)
    }

    @Test
    fun an_older_pc_has_the_key_too() {
        ui = ui.copy(modifiers = false)
        show()
        keyboard()
        endsTheRowOf("Delete")
        layout = PadLayout(hidden = setOf(PadRow.Keys))
        compose.waitForIdle()
        assertEquals(370f, hide().bounds().right.value, 0.5f)
        assertTrue(whole("Update Tether on the PC for Ctrl, Win, Alt and Shift."))
    }

    private val android get() = shadowOf(RuntimeEnvironment.getApplication().getSystemService(InputMethodManager::class.java))

    @Test
    fun it_hides_the_keyboard_but_takes_no_tap_for_the_first_300_ms() {
        show()
        compose.onNodeWithText("Show keyboard").performClick()
        assertTrue(android.isSoftInputVisible)
        compose.mainClock.autoAdvance = false
        keyboard()
        compose.mainClock.advanceTimeBy(200)
        val at = hide().fetchSemanticsNode().boundsInRoot.center
        compose.onRoot().performTouchInput { click(at) }
        compose.mainClock.advanceTimeBy(32)
        assertTrue("too early", android.isSoftInputVisible)
        // Down too early and up in time is the same finger.
        compose.onRoot().performTouchInput { down(at) }
        compose.mainClock.advanceTimeBy(160)
        compose.onRoot().performTouchInput { up() }
        compose.mainClock.advanceTimeBy(32)
        assertTrue("begun too early", android.isSoftInputVisible)
        assertEquals("nor does anything under it", emptyList<InputEvent>(), sent)
        compose.onRoot().performTouchInput { click(at) }
        compose.mainClock.advanceTimeBy(32)
        assertFalse(android.isSoftInputVisible)
    }

    @Test
    fun a_finger_on_a_key_when_the_keyboard_opens_is_not_lost() {
        show()
        compose.onNodeWithText("Esc").performTouchInput { down(center) }
        keyboard()
        compose.onNodeWithText("Esc").performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(listOf<InputEvent>(InputEvent.Key(PcKey.Escape)), sent)
    }

    // Sliding

    private fun places() = listOf(tag("preview"), tag("touchpad"), text("Ctrl"), text("Delete"))

    @Test
    fun while_the_keyboard_slides_everything_stands_still() {
        show()
        val closed = places()
        val open = mutableListOf<List<DpRect>>()
        compose.slide(compose.activity, 0, KEYBOARD, 16, STATUS) { if (it > 0) open += places() else assertEquals(closed, places()) }
        assertEquals("one change", 1, open.distinct().size)
        assertEquals(ABOVE, open[0].last().bottom.value, 0.5f)
        keyboard()
        assertEquals(open[0], places())
        compose.slide(compose.activity, KEYBOARD, 0, 16, STATUS) {
            assertEquals("at $it", if (it > 0) open[0] else closed, places())
        }
    }

    @Test
    fun the_wide_bar_never_offers_to_hide_what_only_begins_to_come() {
        show()
        compose.slide(compose.activity, 0, KEYBOARD, 16, STATUS) {
            assertEquals("opening, at $it", 0, texts(HIDE))
            assertEquals("opening, at $it", if (it > 0) 1 else 0, described(HIDE))
        }
        compose.slide(compose.activity, KEYBOARD, 0, 16, STATUS) { assertEquals("closing, at $it", 0, texts(HIDE)) }
        // A thin strip is there once it has come.
        compose.slide(compose.activity, 0, 48, 16, STATUS) { assertEquals("at $it", if (it == 48) 1 else 0, texts(HIDE)) }
    }

    @Test
    fun a_keyboard_that_is_higher_than_both_ends_of_its_way_covers_nothing() {
        fun high(now: Int, from: Int, to: Int) =
            PhoneKeyboard(WindowInsets(bottom = now), WindowInsets(bottom = from), WindowInsets(bottom = to)).high(Density(1f))
        assertEquals(330, high(now = 100, from = 0, to = 330))
        assertEquals(360, high(now = 360, from = 0, to = 330))
        assertEquals(360, high(now = 360, from = 330, to = 0))
    }

    @Test
    fun half_closed_and_opened_again_nothing_moves() {
        show()
        keyboard()
        val open = places()
        compose.slide(compose.activity, KEYBOARD, 100, 16, STATUS) { if (it > 100) assertEquals(open, places()) }
        compose.slide(compose.activity, 100, KEYBOARD, 16, STATUS) { assertEquals(open, places()) }
    }

    private fun surface(view: View): SurfaceView? = view as? SurfaceView
        ?: (view as? ViewGroup)?.let { group -> (0 until group.childCount).firstNotNullOfOrNull { surface(group.getChildAt(it)) } }

    @Test
    fun the_picture_does_not_start_again() {
        show()
        val before = surface(compose.activity.window.decorView)
        assertNotNull(before)
        compose.slide(compose.activity, 0, KEYBOARD, 16, STATUS) {
            assertSame(before, surface(compose.activity.window.decorView))
        }
        compose.slide(compose.activity, KEYBOARD, 0, 16, STATUS) {
            assertSame(before, surface(compose.activity.window.decorView))
        }
        assertTrue(before!!.isAttachedToWindow)
    }

    /** A PC whose picture stands still until the viewing ends. */
    private class OnePicture : ScreenPort {
        private val packets = LinkedBlockingQueue<ByteArray>(listOf(byteArrayOf(3, 0)))
        @Volatile var opened = 0
        @Volatile var cuts = 0
        override fun open(ask: String): ScreenOpened {
            opened++
            return ScreenOpened.Ok(1, ScreenInfo(listOf(PcScreen(0, "Main screen", true)), 0, 1280, 720))
        }
        override fun next(handle: Long): ByteArray = packets.take()
        override fun wantKey(handle: Long) = Unit
        override fun cut(handle: Long) {
            cuts++
            packets += ByteArray(0)
        }
    }

    @Test
    fun the_viewing_goes_on_while_the_keyboard_opens_and_closes() {
        val port = OnePicture()
        val prefs = ScreenPrefs(RuntimeEnvironment.getApplication())
        val tools = ScreenTools(prefs, { false }) { decoder, ask ->
            ScreenSession(port, decoder, ask, CoroutineScope(Dispatchers.IO), Dispatchers.IO)
        }
        compose.setContent {
            TetherTheme(dark = true) {
                Phone { KeysScreen(ui, {}, preview = { inline -> ScreenPreview(tools, allowed = true, inline = inline) }) }
            }
        }
        compose.insets(compose.activity, navigation = 16, status = STATUS)
        compose.waitUntil { port.opened == 1 }
        val before = surface(compose.activity.window.decorView)
        repeat(2) {
            compose.slide(compose.activity, 0, KEYBOARD, 16, STATUS)
            compose.slide(compose.activity, KEYBOARD, 0, 16, STATUS)
        }
        assertEquals("asked for once", 1, port.opened)
        assertEquals("and never ended", 0, port.cuts)
        assertSame(before, surface(compose.activity.window.decorView))
    }

    @Test
    fun a_held_click_button_is_let_go_once_when_its_row_goes_for_the_keyboard() {
        show()
        compose.onNodeWithText("Left click").performTouchInput { down(center) }
        compose.waitForIdle()
        compose.slide(compose.activity, 0, KEYBOARD, 16, STATUS)
        assertEquals(0, texts("Left click"))
        compose.onRoot().performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(listOf(true, false).map { InputEvent.Button(MouseButton.Left, it) }, sent)
    }

    @Test
    fun a_keyboard_that_grows_changes_the_page_once_and_moves_no_pointer() {
        show()
        keyboard(KEYBOARD - 50)
        val before = places()
        var at = compose.onNodeWithTag("touchpad").fetchSemanticsNode().boundsInRoot.center
        compose.onRoot().performTouchInput { down(at) }
        repeat(5) {
            at += Offset(10f, 0f)
            compose.onRoot().performTouchInput { moveTo(at) }
        }
        compose.waitForIdle()
        assertTrue(sent.isNotEmpty())
        sent.clear()
        val after = mutableListOf<List<DpRect>>()
        compose.slide(compose.activity, KEYBOARD - 50, KEYBOARD, 16, STATUS) {
            after += places()
            compose.onRoot().performTouchInput { moveTo(at) }
        }
        assertEquals("one change", 1, after.distinct().size)
        assertTrue(after[0] != before)
        assertSmall()
        keyboard()
        assertEquals(after[0], places())
    }

    // Keyboards that take little or nothing of the page

    @Test
    fun a_thin_strip_of_a_keyboard_leaves_the_page_as_it_is() {
        show()
        keyboard(48)
        compose.onNodeWithTag("title").assertExists()
        assertEquals(1, described("Full screen"))
        assertEquals(1, texts("Left click"))
        assertTrue("above the strip", text(HIDE).bottom.value <= 824f - 48)
        keyboard(99)
        compose.onNodeWithTag("title").assertExists()
        keyboard(100)
        compose.onNodeWithTag("title").assertDoesNotExist()
        // From all of it to the strip: one change, at the end.
        keyboard()
        val open = places()
        compose.slide(compose.activity, KEYBOARD, 48, 16, STATUS) { if (it > 48) assertEquals("at $it", open, places()) }
        compose.onNodeWithTag("title").assertExists()
    }

    @Test
    fun a_floating_keyboard_is_hidden_by_the_bar_that_opened_it() {
        show()
        compose.onNodeWithText("Show keyboard").performClick()
        assertTrue(android.isSoftInputVisible)
        val before = places()
        compose.insets(compose.activity, navigation = 16, status = STATUS, floating = true)
        assertEquals("the page has all its height", before, places())
        assertEquals(0, texts("Show keyboard"))
        assertEquals(56f, text(HIDE).high, 0.5f)
        compose.onNodeWithText(HIDE).performClick()
        assertFalse(android.isSoftInputVisible)
        keyboard(0)
        assertEquals(1, texts("Show keyboard"))
    }

    // The top bar

    @Test
    fun the_top_bar_goes_with_the_keyboard_and_comes_back() {
        show()
        val before = places()
        compose.onNodeWithTag("title").assertExists()
        keyboard()
        compose.onNodeWithTag("title").assertDoesNotExist()
        assertEquals(0, described("Touchpad settings") + described("Show the PC's screen") + texts("My-PC"))
        assertEquals("under the status bar", STATUS + 6f, tag("preview").top.value, 0.5f)
        // By Android's Back or the keyboard's own arrow: the page only sees that it is gone.
        keyboard(0)
        compose.onNodeWithTag("title").assertExists()
        compose.onNodeWithContentDescription("Show the PC's screen").assertIsOn()
        assertEquals(before, places())
    }

    @Test
    fun when_the_pc_goes_away_the_keyboard_closes_and_the_bar_says_so() {
        show()
        compose.onNodeWithText("Show keyboard").performClick()
        keyboard()
        assertTrue(android.isSoftInputVisible)
        ui = ui.copy(enabled = false, screen = null)
        compose.waitForIdle()
        assertFalse(android.isSoftInputVisible)
        keyboard(0)
        compose.onNodeWithTag("title").assertExists()
        assertEquals(1, texts("My-PC"))
        assertEquals(1, texts("Show keyboard"))
    }

    @Test
    fun the_page_slides_up_once_and_softly() {
        show()
        compose.mainClock.autoAdvance = false
        val from = tag("preview").top.value
        val tops = mutableListOf(from)
        keyboard()
        repeat(15) {
            compose.mainClock.advanceTimeByFrame()
            tops += tag("preview").top.value
        }
        assertEquals("only upwards: $tops", tops.sortedDescending(), tops)
        assertEquals(STATUS + 6f, tops.last(), 0.5f)
        assertTrue("softly: $tops", tops.distinct().size > 4)
        tops.clear()
        keyboard(0)
        repeat(15) {
            compose.mainClock.advanceTimeByFrame()
            tops += tag("preview").top.value
        }
        assertEquals("only downwards: $tops", tops.sorted(), tops)
        assertEquals(from, tops.last(), 0.5f)
    }

    @Test
    fun with_less_movement_it_does_not_slide() {
        motion.scaleFactor = 0f
        show()
        compose.mainClock.autoAdvance = false
        val from = tag("preview").top.value
        val tops = mutableSetOf<Float>()
        keyboard()
        repeat(6) {
            compose.mainClock.advanceTimeByFrame()
            tops += tag("preview").top.value
        }
        assertTrue("$from $tops", tops.all { abs(it - from) < 0.5f || abs(it - STATUS - 6) < 0.5f })
        assertEquals(STATUS + 6f, tag("preview").top.value, 0.5f)
    }

    /** What a pixel of the finger's can have made. */
    private fun assertSmall() = assertTrue(
        "$sent",
        sent.all {
            when (it) {
                is InputEvent.Move -> abs(it.dx) <= 4 && abs(it.dy) <= 4
                is InputEvent.Scroll -> abs(it.dy) <= 4
                else -> false
            }
        },
    )

    private fun dragging(on: String) {
        show()
        // A finger is in the root: that does not move with the page.
        var at = compose.onNodeWithTag(on).fetchSemanticsNode().boundsInRoot.let { Offset(it.center.x, it.top + 90f) }
        fun go(by: Float) {
            at += Offset(0f, by)
            compose.onRoot().performTouchInput { moveTo(at) }
            compose.waitForIdle()
        }
        compose.onRoot().performTouchInput { down(at) }
        repeat(5) { go(10f) }
        assertTrue("$sent", sent.isNotEmpty())
        val before = tag("touchpad").top
        for (open in listOf(true, false)) {
            sent.clear()
            // In the middle of the soft change as well.
            compose.mainClock.autoAdvance = false
            keyboard(if (open) KEYBOARD else 0)
            repeat(12) {
                compose.mainClock.advanceTimeByFrame()
                compose.onRoot().performTouchInput { moveTo(at) }
            }
            compose.mainClock.autoAdvance = true
            compose.waitForIdle()
            assertEquals("the area moved", open, tag("touchpad").top < before)
            assertSmall()
            go(1f)
            assertSmall()
        }
        sent.clear()
        go(10f)
        assertTrue("it goes on: $sent", sent.isNotEmpty())
    }

    @Test
    fun a_finger_on_the_area_does_not_make_the_pointer_jump() = dragging("touchpad")

    @Test
    fun nor_does_one_on_the_strip_scroll() = dragging("scroll")

    @Test
    fun the_air_mouse_goes_on_when_the_keyboard_opens() {
        val gyro = FakeMotion()
        val mouse = AirMouse(gyro) { 0L }
        air = AirUi(mouse, on = true, AirSettings(AirMove.Toggle, AirClick.entries.first()))
        mouse.settings = air!!.settings
        mouse.on = true
        show()
        compose.onNodeWithTag("air circle").performTouchInput { click(center) }
        compose.waitForIdle()
        assertTrue("it runs", gyro.listening)
        compose.slide(compose.activity, 0, KEYBOARD, 16, STATUS) { assertTrue("at $it", gyro.listening) }
        assertEquals(1, gyro.starts)
        compose.slide(compose.activity, KEYBOARD, 0, 16, STATUS) { assertTrue("at $it", gyro.listening) }
    }

    // A screen reader

    /** Every node a screen reader knows, with its number there. */
    private fun nodes(): Map<Int, AccessibilityNodeInfo> {
        val view = (compose.onRoot().fetchSemanticsNode().root as RootForTest)
        val provider = (view as View).accessibilityNodeProvider
        fun all(node: androidx.compose.ui.semantics.SemanticsNode): List<Int> = listOf(node.id) + node.children.flatMap(::all)
        return all(view.semanticsOwner.rootSemanticsNode)
            .mapNotNull { id -> provider.createAccessibilityNodeInfo(id)?.let { id to it } }.toMap()
    }

    private fun lookAt(id: Int) {
        val view = compose.onRoot().fetchSemanticsNode().root as View
        compose.runOnUiThread {
            view.accessibilityNodeProvider.performAction(id, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null)
        }
        compose.waitForIdle()
    }

    private fun seen() = nodes().filterValues { it.isAccessibilityFocused }.keys.singleOrNull()
    private fun id(of: SemanticsNodeInteraction) = of.fetchSemanticsNode().id

    private fun reader() = shadowOf(RuntimeEnvironment.getApplication().getSystemService(AccessibilityManager::class.java)).run {
        setEnabled(true)
        setTouchExplorationEnabled(true)
    }

    @Test
    fun a_screen_reader_in_the_top_bar_goes_to_the_touch_area() {
        reader()
        show()
        for (label in listOf("Touchpad settings", "Show the PC's screen")) {
            lookAt(id(compose.onNodeWithContentDescription(label)))
            assertEquals(id(compose.onNodeWithContentDescription(label)), seen())
            keyboard()
            assertEquals(label, id(compose.onNodeWithTag("touchpad")), seen())
            keyboard(0)
            assertEquals("and stays there", id(compose.onNodeWithTag("touchpad")), seen())
        }
    }

    @Test
    fun a_screen_reader_stays_on_what_stays_and_on_the_button_of_the_keyboard() {
        reader()
        show()
        lookAt(id(compose.onNodeWithText("Esc")))
        keyboard()
        assertEquals(id(compose.onNodeWithText("Esc")), seen())
        keyboard(0)
        lookAt(id(compose.onNodeWithText("Show keyboard")))
        keyboard()
        assertEquals(id(hide()), seen())
        keyboard(0)
        assertEquals(id(compose.onNodeWithText("Show keyboard")), seen())
    }

    // Everywhere it is read

    /** On one line where it is meant to be, and not cut. */
    private fun whole(label: String): Boolean {
        val node = compose.onNodeWithText(label, useUnmergedTree = true)
        val laid = mutableListOf<TextLayoutResult>()
        node.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(laid) }
        return laid.single().let { !it.isLineEllipsized(it.lineCount - 1) && !it.didOverflowHeight }
    }

    private fun everythingIsRead(vararg labels: String) {
        for (size in listOf(1f, 1.3f, 2f)) {
            for (latch in listOf(Latch.Off, Latch.Once, Latch.Locked)) {
                text = size
                ui = ui.copy(mods = if (latch == Latch.Off) emptyMap() else mapOf(PcModifier.Ctrl to latch))
                compose.waitForIdle()
                for (label in labels) assertTrue("$label at $size", whole(label))
                if (latch == Latch.Locked && "Ctrl" in labels) assertTrue("locked at $size", whole("locked"))
            }
        }
    }

    private val keys = arrayOf("Start", "Esc", "Tab", "Enter", "Delete")
    private val toggles = arrayOf("Ctrl", "Win", "Alt", "Shift")

    private fun allSizes() {
        show()
        keyboard(290)
        for (picture in listOf(true, false)) {
            without(picture)
            layout = PadLayout()
            everythingIsRead(*keys, *toggles)
            layout = PadLayout(hidden = setOf(PadRow.Keys))
            everythingIsRead(*toggles)
            layout = PadLayout(hidden = setOf(PadRow.Keys, PadRow.Modifiers))
            everythingIsRead("Left click", "Right click")
            layout = PadLayout(hidden = setOf(PadRow.Keys, PadRow.Modifiers, PadRow.Clicks))
            everythingIsRead(HIDE)
        }
        assertEquals(0, texts("Show keyboard"))
    }

    @Test
    fun every_word_is_whole_on_an_s23_ultra() = allSizes()

    @Test
    @Config(qualifiers = "w360dp-h780dp-xhdpi")
    fun every_word_is_whole_on_a_narrow_phone() = allSizes()

    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    fun every_word_is_whole_on_a_very_narrow_phone() = allSizes()

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    fun on_a_low_phone_the_picture_gives_way_and_everything_is_above_the_keyboard() {
        show()
        keyboard(290)
        assertTrue("${tag("touchpad").high}", tag("touchpad").high >= 55.5f)
        assertTrue("${tag("preview").high}", tag("preview").high >= 110f)
        endsLow(hide().bounds(), 640f - 290)
        // Lower still: rows go, but never the one with the key.
        keyboard(390)
        assertEquals(1, described(HIDE))
        endsLow(hide().bounds(), 640f - 390)
        assertTrue(tag("preview").bottom <= tag("touchpad").top)
    }

    private fun endsLow(row: DpRect, end: Float) = assertTrue("$row", row.bottom.value <= end - 7.5f)

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun lying_down_the_key_ends_the_last_row_beside_the_area() {
        show()
        keyboard(200)
        compose.onNodeWithTag("title").assertDoesNotExist()
        assertEquals("no bar", 0, texts(HIDE) + texts("Show keyboard"))
        val (key, row) = hide().bounds() to text("Delete")
        assertEquals(row.top.value, key.top.value, 0.5f)
        assertEquals(824f - 14, key.right.value, 0.5f)
        assertTrue(key.wide >= 48f && key.bottom.value <= 384f - 200)
        assertTrue(text("Start").left > tag("touchpad").right)
        assertEquals(STATUS + 6f, tag("touchpad").top.value, 0.5f)
        everythingIsRead(*keys, *toggles)
        layout = PadLayout(hidden = setOf(PadRow.Keys))
        everythingIsRead(*toggles)
        assertEquals(text("Shift").top.value, hide().bounds().top.value, 0.5f)
        layout = PadLayout(hidden = setOf(PadRow.Keys, PadRow.Modifiers))
        everythingIsRead("Left click", "Right click")
        layout = PadLayout(hidden = setOf(PadRow.Keys, PadRow.Modifiers, PadRow.Clicks))
        compose.waitForIdle()
        assertEquals(40f, text(HIDE).high, 0.5f)
        keyboard(0)
        layout = PadLayout()
        compose.waitForIdle()
        assertEquals(1, texts("Show keyboard"))
    }

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun lying_down_with_a_high_keyboard_the_key_is_all_there() {
        val moved = PadLayout(listOf(PadRow.Clicks, PadRow.Pad, PadRow.Modifiers, PadRow.Keys, PadRow.Keyboard))
        show()
        for (mine in listOf(PadLayout(), moved)) {
            layout = mine
            keyboard(0)
            // Also when the rows were scrolled away before.
            compose.onNodeWithText(if (mine == moved) "Esc" else "Left click").performScrollTo()
            keyboard(260)
            val (all, seen) = hide().bounds() to hide().getBoundsInRoot()
            assertEquals("cut", all, seen)
            assertEquals(46f, seen.high, 0.5f)
            assertTrue("$seen", seen.top.value >= STATUS + 6 && seen.bottom.value <= 384f - 260)
        }
    }

    /** The camera's hole is at the side then, and the status bar above. */
    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun lying_down_nothing_is_under_the_camera() {
        show()
        compose.insets(compose.activity, navigation = 16, keyboard = 200, status = STATUS, camera = 40)
        assertTrue(tag("touchpad").left.value >= 40 + 13.5f)
        assertEquals(STATUS + 6f, tag("touchpad").top.value, 0.5f)
    }
}
