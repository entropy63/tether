package app.tether.phone

import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.tether.phone.input.InputEvent
import app.tether.phone.input.InputPort
import app.tether.phone.input.InputSession
import app.tether.phone.input.MouseButton
import app.tether.phone.input.PadSettings
import app.tether.phone.input.TouchpadPrefs
import app.tether.phone.link.Answer
import app.tether.phone.link.Blocked
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcState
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
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.keys.KeysScreen
import app.tether.phone.ui.keys.KeysTab
import app.tether.phone.ui.keys.KeysUi
import app.tether.phone.ui.keys.PadLayout
import app.tether.phone.ui.keys.PadRow
import app.tether.phone.ui.keys.TouchFeel
import app.tether.phone.ui.keys.TuneActions
import app.tether.phone.ui.keys.sensitivityAt
import app.tether.phone.ui.screen.FullActions
import app.tether.phone.ui.screen.FullScreenContent
import app.tether.phone.ui.screen.PaneUi
import app.tether.phone.ui.screen.ScreenTools
import app.tether.phone.ui.theme.TetherTheme
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicInteger
import kotlin.math.abs
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** No letter of it is cut off. With the real font: `GraphicsMode.NATIVE`. */
internal fun SemanticsNodeInteraction.whole() {
    val results = mutableListOf<TextLayoutResult>()
    performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(results) }
    val text = results.single()
    val words = text.layoutInput.text.text
    val lines = 0 until text.lineCount
    assertFalse(words, lines.any(text::isLineEllipsized))
    // `hasVisualOverflow` is no use here: it also says so of a text narrower than its room.
    assertTrue(words, lines.all { text.getLineRight(it) - text.getLineLeft(it) <= text.size.width + 1 })
    assertTrue(words, text.getLineBottom(lines.last) <= text.size.height + 1)
    assertEquals(words, text.size, fetchSemanticsNode().size)
}

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class TouchpadPanelTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val sent = mutableListOf<InputEvent>()
    private var ui by mutableStateOf(KeysUi("My-PC", enabled = true, modifiers = true))
    private var settings by mutableStateOf(PadSettings())
    private var tuning by mutableStateOf(true)
    private var arranged = 0

    private fun show(
        text: Float = 1f,
        direction: LayoutDirection = LayoutDirection.Ltr,
        preview: (@Composable (Boolean) -> Unit)? = null,
    ) {
        compose.setContent {
            CompositionLocalProvider(
                LocalDensity provides Density(LocalDensity.current.density, text),
                LocalLayoutDirection provides direction,
            ) {
                TetherTheme(dark = true) {
                    WithBottomBar(Tab.Keys, {}) {
                        KeysScreen(
                            ui, { sent += it }, settings = settings, preview = preview, tuning = tuning,
                            feel = TouchFeel(settings.sensitivity / 100f),
                            tune = TuneActions({ tuning = !tuning }, { settings = it }, { arranged++ }),
                        )
                    }
                }
            }
        }
        compose.waitForIdle()
    }

    private fun bounds(tag: String) = compose.onNodeWithTag(tag).getUnclippedBoundsInRoot()

    @Test
    fun the_header_button_opens_and_closes_it() {
        tuning = false
        show()
        compose.onNodeWithText("Smooth pointer").assertDoesNotExist()
        compose.onNodeWithContentDescription("Touchpad settings").performClick()
        compose.onNodeWithText("Smooth pointer").assertExists()
        compose.onNodeWithContentDescription("Touchpad settings").performClick()
        compose.onNodeWithText("Smooth pointer").assertDoesNotExist()
    }

    @Test
    fun only_the_touch_area_is_above_it_and_it_works() {
        settings = PadSettings(PadLayout(PadRow.entries.reversed()))
        show()
        compose.onNodeWithText("Show keyboard").assertDoesNotExist()
        compose.onNodeWithText("Changes work at once. Try them on the touch area above.").assertExists()
        compose.onNodeWithTag("touchpad").performTouchInput {
            down(Offset(60f, 60f))
            repeat(5) { moveBy(Offset(20f, 0f)) }
            up()
        }
        compose.waitForIdle()
        assertTrue(sent.isNotEmpty() && sent.all { it is InputEvent.Move })
    }

    @Test
    fun the_slider_goes_in_tens_from_50_to_400() {
        assertEquals(listOf(50, 50, 100, 230, 400, 400), listOf(-1f, 0f, 1 / 7f, 0.52f, 1f, 9f).map(::sensitivityAt))
        show()
        compose.onNodeWithTag("sensitivity").performTouchInput { down(center); moveTo(centerRight); up() }
        compose.waitForIdle()
        assertEquals(400, settings.sensitivity)
        compose.onNodeWithTag("sensitivity").performSemanticsAction(SemanticsActions.SetProgress) { it(80f) }
        compose.waitForIdle()
        assertEquals(80, settings.sensitivity)
        compose.onNodeWithText("80%").assertExists()
    }

    @Test
    fun a_tap_on_the_slider_sets_it_too() {
        show()
        compose.onNodeWithTag("sensitivity").performTouchInput { down(centerRight - Offset(1f, 0f)); up() }
        compose.waitForIdle()
        assertEquals(400, settings.sensitivity)
    }

    /** With 3 dp to spare to either side, for a finger that rolls as it lifts. */
    @Test
    @Config(qualifiers = "w360dp-h780dp-xhdpi")
    fun a_finger_reaches_every_step_on_a_narrow_phone() {
        show()
        for (percent in 50..400 step 10) for (off in listOf(0.dp, (-3).dp, 3.dp)) {
            val slider = compose.onNodeWithTag("sensitivity")
            slider.performTouchInput {
                down(center)
                moveTo(if (percent < 230) centerRight else centerLeft)
            }
            // The screen tells of one move a frame.
            compose.waitForIdle()
            slider.performTouchInput {
                val knob = 14.dp.toPx()
                moveTo(Offset(knob + (width - 2 * knob) * (percent - 50) / 350f + off.toPx(), centerY))
                up()
            }
            compose.waitForIdle()
            assertEquals("$percent, $off beside it", percent, settings.sensitivity)
        }
    }

    @Test
    fun the_slider_follows_the_finger_from_right_to_left_too() {
        show(direction = LayoutDirection.Rtl)
        compose.onNodeWithTag("sensitivity").performTouchInput { down(center); moveTo(centerRight); up() }
        compose.waitForIdle()
        assertEquals(50, settings.sensitivity)
    }

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    fun scrolling_the_panel_over_the_slider_changes_nothing() {
        show(text = 2f)
        val slider = compose.onNodeWithTag("sensitivity").performScrollTo()
        val before = bounds("sensitivity").top
        slider.performTouchInput { swipeUp(centerY, centerY - 60.dp.toPx()) }
        compose.waitForIdle()
        assertTrue("it scrolled", bounds("sensitivity").top < before - 20.dp)
        assertEquals(100, settings.sensitivity)
    }

    @Test
    fun smoothing_is_a_switch_and_an_older_pc_says_why_not() {
        show()
        compose.onNodeWithText("Smooth pointer").assertIsOff().performClick()
        compose.waitForIdle()
        assertTrue(settings.smooth)
        ui = ui.copy(oldForSmooth = true)
        compose.onNodeWithText("Smooth pointer").assertIsOff().assertIsNotEnabled()
        compose.onNodeWithText("Update Tether on the PC to use this.").assertExists()
        assertTrue("the choice is kept", settings.smooth)
    }

    @Test
    fun without_the_pc_it_says_so_and_still_takes_choices() {
        ui = ui.copy(enabled = false)
        show()
        compose.onNodeWithText("Connect to your PC to try changes here.").assertExists()
        compose.onNodeWithText("Smooth pointer").performClick()
        compose.waitForIdle()
        assertTrue(settings.smooth)
    }

    @Test
    fun it_opens_again_and_again_with_a_pc_that_is_too_old_for_all_of_it() {
        ui = KeysUi("My-PC", enabled = false, needsUpdate = true, oldForSmooth = true)
        tuning = false
        show()
        val whole = "Update Tether on the PC to use this phone as its mouse and keyboard."
        repeat(3) {
            compose.onNodeWithText(whole).assertExists()
            compose.onNodeWithTag("touchpad").assertDoesNotExist()
            compose.onNodeWithContentDescription("Touchpad settings").performClick()
            compose.onNodeWithTag("touchpad").assertExists()
            compose.onNodeWithText("Smooth pointer").assertIsNotEnabled()
            // It is connected, so "Connect to your PC" would be wrong.
            compose.onNodeWithText(whole).assertExists()
            compose.onNodeWithContentDescription("Touchpad settings").performClick()
        }
    }

    @Test
    fun back_and_a_pull_down_close_it_and_arrange_opens() {
        show()
        compose.onNodeWithText("Arrange buttons").performClick()
        assertEquals(1, arranged)
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
        assertFalse(tuning)
        tuning = true
        compose.waitForIdle()
        compose.onNodeWithTag("panel handle").performTouchInput { swipeDown(centerY, centerY + 200.dp.toPx()) }
        compose.waitForIdle()
        assertFalse(tuning)
    }

    @Test
    @Config(qualifiers = "w823dp-h384dp-land-xhdpi")
    fun lying_down_it_stands_where_the_buttons_were() {
        show()
        val panel = compose.onNodeWithTag("touchpad panel").getUnclippedBoundsInRoot()
        assertTrue(panel.left > compose.onNodeWithTag("touchpad").getUnclippedBoundsInRoot().right)
        compose.onNodeWithText("Changes work at once. Try them on the touch area.").assertExists()
    }

    @Test
    fun the_screen_button_waits_until_it_closes() {
        ui = ui.copy(screen = true)
        show()
        val button = compose.onNodeWithContentDescription("Show the PC's screen")
        button.assertIsOn().assertIsNotEnabled()
        tuning = false
        compose.waitForIdle()
        button.assertIsOn().assertIsEnabled()
    }

    @Test
    fun every_control_is_there_with_very_large_text() {
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, 2f)) {
                TetherTheme(dark = true) { KeysScreen(ui, {}, tuning = true) }
            }
        }
        compose.onNodeWithText("Arrange buttons").performScrollTo().assertIsDisplayed()
        val pad = compose.onNodeWithTag("touchpad").getUnclippedBoundsInRoot()
        assertTrue((pad.bottom - pad.top).value >= 150)
    }

    private fun theTitleStays(text: Float) {
        tuning = false
        show(text, preview = {})
        fun width() = compose.onNodeWithTag("title").getUnclippedBoundsInRoot().let { it.right - it.left }
        val away = width()
        for (screen in listOf(false, true)) {
            ui = ui.copy(screen = screen)
            compose.waitForIdle()
            assertEquals(away.value, width().value, 0f)
        }
    }

    @Test
    @Config(qualifiers = "w360dp-h780dp-xhdpi")
    fun the_title_keeps_its_size_when_the_pc_comes() = theTitleStays(1f)

    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    fun the_title_keeps_its_size_on_a_narrow_phone() = theTitleStays(1f)

    @Test
    fun the_title_keeps_its_size_with_very_large_text() = theTitleStays(2f)

    // What a finger holds while the panel opens or closes.

    @Test
    fun a_held_click_button_is_let_go_when_it_opens() {
        tuning = false
        show()
        compose.onNodeWithText("Left click").performTouchInput { down(center) }
        compose.waitForIdle()
        assertEquals(listOf<InputEvent>(InputEvent.Button(MouseButton.Left, true)), sent)
        tuning = true
        compose.waitForIdle()
        assertEquals(
            listOf<InputEvent>(InputEvent.Button(MouseButton.Left, true), InputEvent.Button(MouseButton.Left, false)),
            sent,
        )
    }

    private fun dragging(picture: Boolean) {
        ui = ui.copy(screen = true.takeIf { picture })
        // The area is the last of them: it goes a long way when the panel opens.
        settings = PadSettings(PadLayout(PadRow.entries.reversed(), padHeight = 200))
        tuning = false
        show(preview = { inline -> if (inline) Box(Modifier.fillMaxWidth().height(200.dp)) })
        val button = compose.onNodeWithContentDescription("Touchpad settings").fetchSemanticsNode().boundsInRoot.center
        val pad = compose.onNodeWithTag("touchpad").fetchSemanticsNode().boundsInRoot
        val top = bounds("touchpad").top
        compose.onRoot().performTouchInput {
            val at = pad.topLeft + Offset(60f, 60f)
            down(at)
            up()
            down(at)
            repeat(5) { moveBy(Offset(20f, 0f)) }
        }
        compose.waitForIdle()
        assertTrue("$sent", InputEvent.Button(MouseButton.Left, true) in sent)
        for (open in listOf(true, false)) {
            sent.clear()
            compose.onRoot().performTouchInput {
                down(1, button)
                up(1)
            }
            compose.waitForIdle()
            assertEquals(open, tuning)
            assertEquals("the area went up", open, bounds("touchpad").top < top)
            assertEquals(emptyList<InputEvent>(), sent)
            compose.onRoot().performTouchInput { moveBy(0, Offset(1f, 1f)) }
            compose.waitForIdle()
            assertTrue("$sent", sent.all { it is InputEvent.Move && abs(it.dx) <= 4 && abs(it.dy) <= 4 })
        }
        sent.clear()
        compose.onRoot().performTouchInput { up(0) }
        compose.waitForIdle()
        assertEquals(listOf<InputEvent>(InputEvent.Button(MouseButton.Left, false)), sent)
    }

    @Test
    fun a_drag_goes_on_while_another_finger_opens_and_closes_it() = dragging(picture = false)

    @Test
    fun a_drag_goes_on_when_the_picture_goes_too() = dragging(picture = true)

    @Test
    @Config(qualifiers = "w823dp-h384dp-land-xhdpi")
    fun a_drag_goes_on_lying_down() {
        tuning = false
        show()
        val pad = compose.onNodeWithTag("touchpad")
        pad.performTouchInput {
            down(Offset(60f, 60f))
            up()
            down(Offset(60f, 60f))
            repeat(5) { moveBy(Offset(20f, 0f)) }
        }
        compose.waitForIdle()
        for (open in listOf(true, false)) {
            sent.clear()
            tuning = open
            compose.waitForIdle()
            pad.performTouchInput { moveBy(Offset(20f, 0f)) }
            compose.waitForIdle()
            assertTrue("$sent", sent.isNotEmpty() && sent.all { it is InputEvent.Move && it.dx > 0 && it.dy == 0 })
        }
        pad.performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(InputEvent.Button(MouseButton.Left, false), sent.last())
    }

    // Size and reach.

    // With the real font: `GraphicsMode.NATIVE`.
    private fun everythingFits(text: Float) {
        show(text)
        val panel = bounds("touchpad panel")
        val screen = compose.onRoot().getUnclippedBoundsInRoot()
        val clear = if (screen.right > screen.bottom) bounds("side bar").right <= panel.left && panel.bottom <= screen.bottom
        else panel.bottom <= bounds("bottom bar").top
        assertTrue("$panel is clear of the bar", clear)
        for (control in listOf(
            compose.onNodeWithTag("sensitivity"),
            compose.onNodeWithText("Smooth pointer"),
            compose.onNodeWithText("Arrange buttons"),
        )) {
            control.performScrollTo().assertIsDisplayed()
            val at = control.getUnclippedBoundsInRoot()
            assertTrue("$at", at.bottom - at.top >= 48.dp && at.right - at.left >= 48.dp)
            assertTrue("$at in $panel", at.left >= panel.left && at.right <= panel.right)
        }
        val handle = bounds("panel handle")
        assertTrue("$handle", handle.bottom - handle.top >= 48.dp && handle.top >= panel.top)
        val words = compose.onAllNodes(
            SemanticsMatcher.keyIsDefined(SemanticsActions.GetTextLayoutResult)
                .and(hasAnyAncestor(hasTestTag("touchpad panel"))),
            useUnmergedTree = true,
        )
        val count = words.fetchSemanticsNodes().size
        assertEquals(10, count)
        repeat(count) { words[it].whole() }
        val pad = bounds("touchpad")
        assertTrue("$pad", pad.bottom - pad.top >= 48.dp && pad.right - pad.left >= 150.dp)
        // The title is whole whatever stands beside it, and that stays on the screen.
        for (name in listOf("My-PC", "A-PC-WITH-A-LONG-NAME")) {
            for (screen in listOf(null, true)) {
                ui = ui.copy(pcName = name, screen = screen)
                compose.waitForIdle()
                val title = compose.onNodeWithTag("title")
                title.whole()
                val button = compose.onNodeWithContentDescription("Touchpad settings").getUnclippedBoundsInRoot()
                assertEquals(48f, (button.right - button.left).value, 0.6f)
                assertEquals(48f, (button.bottom - button.top).value, 0.6f)
                // It takes a finger 4 dp around what is drawn.
                assertEquals(panel.right.value, button.right.value, 0.6f)
                assertTrue(title.getUnclippedBoundsInRoot().right < button.left)
            }
        }
    }

    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun it_fits_a_narrow_phone() = everythingFits(1f)

    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun it_fits_a_narrow_phone_with_very_large_text() = everythingFits(2f)

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun it_fits_a_small_phone() = everythingFits(1f)

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun it_fits_a_small_phone_with_very_large_text() = everythingFits(2f)

    @Test
    @Config(qualifiers = "w823dp-h384dp-land-xhdpi")
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun it_fits_lying_down() = everythingFits(1f)

    @Test
    @Config(qualifiers = "w640dp-h360dp-land-xhdpi")
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun it_fits_a_small_phone_lying_down_with_very_large_text() = everythingFits(2f)

    @Test
    fun the_header_button_is_touched_up_to_its_edges() {
        tuning = false
        show()
        val button = compose.onNodeWithContentDescription("Touchpad settings")
        for (open in listOf(true, false)) {
            button.performTouchInput {
                down(if (open) Offset(1f, centerY) else Offset(centerX, bottom - 1))
                up()
            }
            compose.waitForIdle()
            assertEquals(open, tuning)
        }
    }

    // The tab: what is stored, what the PC hears, and the picture.

    /** What reached the pretend PC. */
    private class Heard : InputPort {
        val messages = CopyOnWriteArrayList<String>()
        override fun open(): Answer<Long> = Answer.Ok(1)
        override fun send(handle: Long, events: String): Answer<Blocked?> = Answer.Ok(null).also { messages += events }
        override fun close(handle: Long) = Unit

        /** Everything since the last time. */
        fun all() = messages.joinToString("").also { messages.clear() }
    }

    private fun online(state: PcState) = LinkUi(Phase.Online, "My-PC", state)
    private val new = SampleState.copy(input = true, modifiers = true, middle = true, smooth = true, screen = true)
    private val stored get() = TouchpadPrefs(RuntimeEnvironment.getApplication())

    private var arranging by mutableStateOf(false)

    private fun tab(link: () -> LinkUi, port: InputPort = Heard(), tools: ScreenTools? = null) {
        val scope = CoroutineScope(Dispatchers.Unconfined)
        compose.setContent {
            TetherTheme(dark = true) {
                KeysTab(
                    link(),
                    { InputSession(port, scope, Dispatchers.Unconfined) { SystemClock.uptimeMillis() } },
                    {}, screen = tools, arranging = arranging, arrange = { arranging = it },
                )
            }
        }
        compose.waitForIdle()
    }

    private fun tapTune() {
        compose.onNodeWithContentDescription("Touchpad settings").performClick()
        compose.waitForIdle()
    }

    private fun went(heard: String) = Regex("\"dx\":(-?\\d+)").findAll(heard).sumOf { it.groupValues[1].toInt() }

    @Test
    fun a_change_reaches_a_finger_that_is_down_and_is_stored() {
        val port = Heard()
        tab({ online(new) }, port)
        tapTune()
        val pad = compose.onNodeWithTag("touchpad")
        pad.performTouchInput {
            down(Offset(60f, 60f))
            repeat(5) { moveBy(Offset(20f, 0f)) }
        }
        compose.waitForIdle()
        fun far(): Int {
            port.all()
            pad.performTouchInput {
                // As long a rest each time: how fast it goes counts too.
                advanceEventTime(200)
                repeat(5) { moveBy(Offset(20f, 0f)) }
            }
            compose.waitForIdle()
            return went(port.all())
        }
        val usual = far()
        compose.onNodeWithTag("sensitivity").performSemanticsAction(SemanticsActions.SetProgress) { it(200f) }
        compose.waitForIdle()
        val twice = far()
        assertTrue("$usual, then $twice", usual > 0 && twice in usual * 2 - 2..usual * 2 + 2)
        assertEquals(200, stored.read().sensitivity)
        compose.onNodeWithTag("sensitivity").performSemanticsAction(SemanticsActions.SetProgress) { it(400f) }
        compose.waitForIdle()
        val most = far()
        assertTrue("$usual, then $most", most in usual * 4 - 4..usual * 4 + 4)
        assertEquals(400, stored.read().sensitivity)
    }

    @Test
    fun opening_it_lets_go_of_the_toggles_and_a_drag_goes_on() {
        val port = Heard()
        tab({ online(new) }, port)
        compose.onNodeWithText("Ctrl").performClick()
        compose.onNodeWithText("Ctrl").performClick()
        compose.onNodeWithText("Shift").performClick()
        compose.onNodeWithText("locked", useUnmergedTree = true).assertExists()
        val button = compose.onNodeWithContentDescription("Touchpad settings").fetchSemanticsNode().boundsInRoot.center
        val at = compose.onNodeWithTag("touchpad").fetchSemanticsNode().boundsInRoot.topLeft + Offset(60f, 60f)
        compose.onRoot().performTouchInput {
            down(at)
            up()
            down(at)
            repeat(5) { moveBy(Offset(20f, 0f)) }
        }
        compose.waitForIdle()
        val before = port.all()
        assertTrue(before, """{"do":"button","button":"left","down":true}""" in before && """"modifier":"ctrl","down":true""" in before)
        compose.onRoot().performTouchInput {
            down(1, button)
            up(1)
        }
        compose.waitForIdle()
        val opening = port.all()
        assertTrue(opening, """"modifier":"ctrl","down":false""" in opening)
        assertFalse(opening, "\"button\"" in opening)
        compose.onRoot().performTouchInput {
            moveBy(0, Offset(20f, 0f))
            up(0)
        }
        compose.waitForIdle()
        val after = port.all()
        assertTrue(after, "\"move\"" in after && """"button":"left","down":false""" in after)
        // Trying it out is a plain click.
        compose.onRoot().performTouchInput {
            advanceEventTime(1_000)
            down(at)
            up()
        }
        // Until it cannot become a double tap any more.
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        val click = port.all()
        assertTrue(click, "\"click\"" in click)
        assertFalse(click, "\"hold\"" in click)
        tapTune()
        compose.onNodeWithText("locked", useUnmergedTree = true).assertDoesNotExist()
        compose.onNodeWithText("once", useUnmergedTree = true).assertDoesNotExist()
    }

    @Test
    @Config(qualifiers = "w800dp-h450dp-land-xhdpi")
    fun a_change_reaches_a_finger_that_is_down_in_full_screen() {
        var feel by mutableStateOf(TouchFeel())
        val info = ScreenInfo(listOf(PcScreen(0, "Screen 1", true)), 0, 1280, 720)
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
            down(Offset(200f, 200f))
            repeat(5) { moveBy(Offset(20f, 0f)) }
        }
        fun far(): Int {
            compose.waitForIdle()
            sent.clear()
            pad.performTouchInput {
                // As long a rest each time: how fast it goes counts too.
                advanceEventTime(200)
                repeat(5) { moveBy(Offset(20f, 0f)) }
            }
            compose.waitForIdle()
            return sent.sumOf { (it as InputEvent.Move).dx }
        }
        val usual = far()
        feel = TouchFeel(sensitivity = 0.5f)
        val half = far()
        assertTrue("$usual, then $half", usual > 0 && half in usual / 2 - 2..usual / 2 + 2)
    }

    @Test
    fun how_long_a_move_took_is_said_only_when_wanted_and_understood() {
        val port = Heard()
        var link by mutableStateOf(online(new))
        tab({ link }, port)
        tapTune()
        fun timed(): Boolean {
            compose.waitForIdle()
            port.all()
            compose.onNodeWithTag("touchpad").performTouchInput {
                down(Offset(60f, 60f))
                repeat(5) { moveBy(Offset(20f, 0f)) }
                up()
            }
            compose.waitForIdle()
            val heard = port.all()
            assertTrue(heard, "\"move\"" in heard)
            return "\"over\"" in heard
        }
        assertFalse(timed())
        compose.onNodeWithText("Smooth pointer").performClick()
        assertTrue(timed())
        link = online(new.copy(smooth = false))
        assertFalse(timed())
        compose.onNodeWithText("Update Tether on the PC to use this.").assertExists()
        // Kept for a PC that can.
        assertTrue(stored.read().smooth)
        link = online(new)
        assertTrue(timed())
        compose.onNodeWithText("Smooth pointer").assertIsOn()
    }

    @Test
    fun arranging_lets_go_of_everything_and_then_reaches_the_pc_with_nothing() {
        val port = Heard()
        var link by mutableStateOf(online(new))
        tab({ link }, port)
        tapTune()
        val at = compose.onNodeWithTag("touchpad").fetchSemanticsNode().boundsInRoot.topLeft + Offset(60f, 60f)
        compose.onRoot().performTouchInput {
            down(at)
            up()
            down(at)
            repeat(5) { moveBy(Offset(20f, 0f)) }
        }
        compose.waitForIdle()
        assertTrue(""""button":"left","down":true""" in port.all())
        compose.runOnUiThread { arranging = true }
        compose.waitForIdle()
        val entering = port.all()
        assertTrue(entering, """"button":"left","down":false""" in entering)
        compose.onRoot().performTouchInput { up() }
        compose.waitForIdle()
        port.all()
        for (row in PadRow.entries) {
            val node = compose.onNodeWithTag("row ${row.id}")
            node.performScrollTo().performTouchInput {
                down(center)
                up()
            }
            compose.onNodeWithTag("grip ${row.id}").performTouchInput {
                down(center)
                repeat(5) { moveBy(Offset(0f, 10.dp.toPx())) }
                up()
            }
        }
        compose.waitForIdle()
        assertEquals("", port.all().replace("[]", ""))
        // The connection goes: the draft does not.
        link = LinkUi(Phase.Off, "My-PC", null)
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Hide Keyboard button").performScrollTo().performClick()
        compose.onNodeWithText("Done").performClick()
        compose.waitForIdle()
        assertFalse(arranging)
        assertEquals(setOf(PadRow.Keyboard), stored.read().layout.hidden)
        assertNotEquals(PadRow.entries.toList(), stored.read().layout.order)
    }

    @Test
    fun arranging_saves_with_done_and_only_then() {
        stored.save(PadSettings(sensitivity = 70, smooth = true))
        tab({ online(new) })
        tapTune()
        fun arrange(end: String) {
            compose.onNodeWithText("Arrange buttons").performScrollTo().performClick()
            compose.onNodeWithTag("touchpad").assertDoesNotExist()
            compose.onNodeWithContentDescription("Hide ${PadRow.Keys.label}").performClick()
            compose.onNodeWithText(end).performClick()
            compose.waitForIdle()
            // Back where it was opened.
            compose.onNodeWithTag("touchpad panel").assertExists()
        }
        arrange("Cancel")
        assertEquals(PadSettings(sensitivity = 70, smooth = true), stored.read())
        arrange("Done")
        assertEquals(PadSettings(PadLayout(hidden = setOf(PadRow.Keys)), 70, true), stored.read())
        tapTune()
        compose.onNodeWithText("Esc").assertDoesNotExist()
        compose.onNodeWithText("Ctrl").assertExists()
    }

    @Test
    fun what_was_chosen_is_there_the_next_time() {
        stored.save(PadSettings(sensitivity = 70, smooth = true))
        tab({ LinkUi(Phase.Off, "My-PC", null) })
        tapTune()
        compose.onNodeWithText("70%").assertExists()
        compose.onNodeWithText("Smooth pointer").assertIsOn()
        compose.onNodeWithText("Connect to your PC to try changes here.").assertExists()
    }

    @Test
    fun a_pc_too_old_for_input_is_too_old_to_smooth() {
        tab({ online(SampleState.copy(input = false)) })
        tapTune()
        compose.onNodeWithText("Smooth pointer").assertIsOff().assertIsNotEnabled()
        compose.onNodeWithText("Update Tether on the PC to use this.").assertExists()
    }

    /** A PC that shows its screen until it is cut off, and what was asked of it. */
    private class Showing : ScreenPort {
        val opened = AtomicInteger()
        val cut = CopyOnWriteArrayList<Long>()
        /** The viewings that wait for a picture now. */
        val waiting = CopyOnWriteArrayList<Long>()
        private val ends = ConcurrentHashMap<Long, CountDownLatch>()

        override fun open(ask: String): ScreenOpened {
            val handle = opened.incrementAndGet().toLong()
            ends[handle] = CountDownLatch(1)
            return ScreenOpened.Ok(handle, ScreenInfo(listOf(PcScreen(0, "Screen 1", true)), 0, 1280, 720))
        }

        override fun next(handle: Long): ByteArray {
            waiting += handle
            ends.getValue(handle).await()
            waiting -= handle
            return ByteArray(0)
        }

        override fun wantKey(handle: Long) = Unit

        override fun cut(handle: Long) {
            cut += handle
            ends.getValue(handle).countDown()
        }
    }

    @Test
    fun the_picture_comes_back_when_it_closes_also_on_mobile_data() {
        val port = Showing()
        val prefs = ScreenPrefs(RuntimeEnvironment.getApplication())
        prefs.on = true
        val scope = CoroutineScope(Dispatchers.Unconfined)
        val tools = ScreenTools(prefs, { true }) { decoder, ask ->
            ScreenSession(port, decoder, ask, scope, Dispatchers.IO)
        }
        fun waiting(vararg handles: Long) = compose.waitUntil(5_000) { port.waiting == handles.toList() }
        tab({ online(new) }, tools = tools)
        compose.onNodeWithText("uses mobile data", substring = true).performClick()
        waiting(1)
        assertEquals(emptyList<Long>(), port.cut)
        tapTune()
        compose.onNodeWithTag("preview").assertDoesNotExist()
        // Nothing runs for a picture that is not seen.
        waiting()
        assertEquals(listOf(1L), port.cut)
        assertEquals(1, port.opened.get())
        tapTune()
        compose.onNodeWithTag("preview").assertExists()
        // Without another tap.
        waiting(2)
        assertEquals(listOf(1L), port.cut)
        compose.onNodeWithText("uses mobile data", substring = true).assertDoesNotExist()
    }
}
