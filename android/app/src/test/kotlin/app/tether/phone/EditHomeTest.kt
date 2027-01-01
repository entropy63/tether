package app.tether.phone

import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.input.InputModeManager
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.WindowInfo
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.requestFocus
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Mic
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.ui.home.EditHomeScreen
import app.tether.phone.ui.home.HomeBox
import app.tether.phone.ui.home.HomeBox.Gamepad
import app.tether.phone.ui.home.HomeBox.Lights
import app.tether.phone.ui.home.HomeBox.Output
import app.tether.phone.ui.home.HomeBox.PhoneSound
import app.tether.phone.ui.home.HomeBox.Power
import app.tether.phone.ui.home.HomeBox.Projection
import app.tether.phone.ui.home.HomeBox.Sound
import app.tether.phone.ui.home.HomeBox.Timer
import app.tether.phone.ui.home.HomeBox.TvMode
import app.tether.phone.ui.home.HomeLayout
import app.tether.phone.ui.home.HomeLayouts
import app.tether.phone.ui.home.Sight
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** "Edit Home" under a pretend finger, with a screen reader's actions and with a keyboard. */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class EditHomeTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val full = SampleState.copy(apps = true, gamepad = true, mixer = true, mic = Mic(80, false), downloads = true)
    private var pc by mutableStateOf<PcState?>(full)
    private var kept by mutableStateOf(HomeLayouts())
    private var saves = 0
    private var left = 0
    private var text by mutableStateOf(1f)
    private var rtl by mutableStateOf(false)
    private val all = Sight()

    private val screen = @Composable {
        val state = pc
        CompositionLocalProvider(
            LocalDensity provides Density(LocalDensity.current.density, text),
            LocalLayoutDirection provides if (rtl) LayoutDirection.Rtl else LayoutDirection.Ltr,
        ) {
            TetherTheme(dark = true) {
                Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                    EditHomeScreen(
                        homeUi(LinkUi(if (state == null) Phase.Off else Phase.Online, "My-PC", state, state ?: full)), kept,
                        save = { kept = kept.with(it); saves++ }, done = { left++ },
                    )
                }
            }
        }
    }

    private fun order(column: Int = 0, layout: HomeLayout = kept.one) = layout.seen(column, all)
    private fun bounds(tag: String) = compose.onNodeWithTag(tag).getUnclippedBoundsInRoot()
    private fun wide(tag: String) = bounds(tag).let { it.right - it.left }

    private fun down(tag: String) = compose.onNodeWithTag(tag).performTouchInput { down(center) }

    /** By this much from where the finger is, on the whole screen: what it holds goes along. */
    private fun move(x: Dp, y: Dp) {
        compose.onRoot().performTouchInput { repeat(10) { moveBy(Offset(x.toPx() / 10, y.toPx() / 10)) } }
        compose.waitForIdle()
    }

    private fun up() {
        compose.onRoot().performTouchInput { up() }
        compose.waitForIdle()
    }

    private fun drag(tag: String, x: Dp, y: Dp) {
        down(tag)
        move(x, y)
        up()
    }

    private fun actions(box: HomeBox) =
        compose.onNodeWithTag("edit ${box.id}").fetchSemanticsNode().config[SemanticsActions.CustomActions]

    private fun act(box: HomeBox, label: String) {
        compose.runOnUiThread { actions(box).single { it.label == label }.action() }
        compose.waitForIdle()
    }

    private fun click(tag: String) {
        compose.onNodeWithTag(tag).performScrollTo().performClick()
        compose.waitForIdle()
    }

    @Test
    fun a_box_is_dragged_by_its_handle() {
        compose.setContent(screen)
        drag("grip power", 0.dp, 130.dp)
        assertEquals(listOf(Sound, Output, Power, Projection), order().take(4))
        assertEquals("kept once, as it was let go", 1, saves)
        // From the left half to the right one.
        drag("grip sound", 190.dp, 0.dp)
        assertEquals(listOf(Output, Sound), order().take(2))
    }

    @Test
    fun a_box_is_held_anywhere_and_then_dragged() {
        compose.setContent(screen)
        compose.onNodeWithTag("edit power").performTouchInput { down(Offset(60.dp.toPx(), 70.dp.toPx())) }
        compose.mainClock.advanceTimeBy(700)
        compose.onNodeWithTag("gap").assertExists()
        move(0.dp, 130.dp)
        up()
        assertEquals(listOf(Sound, Output, Power), order().take(3))
        compose.onNodeWithTag("gap").assertDoesNotExist()
        // Not held, it is the page that moves.
        compose.onNodeWithTag("edit power").performTouchInput { down(Offset(60.dp.toPx(), 70.dp.toPx())) }
        move(0.dp, (-150).dp)
        up()
        assertEquals(1, saves)
    }

    @Test
    fun held_and_let_go_nothing_changes() {
        compose.setContent(screen)
        for (box in listOf(Power, Sound, Output, Projection)) {
            compose.onNodeWithTag("edit ${box.id}").performTouchInput { down(Offset(60.dp.toPx(), 20.dp.toPx())) }
            compose.mainClock.advanceTimeBy(700)
            up()
        }
        assertEquals(0, saves)
    }

    @Test
    fun at_the_edge_the_page_goes_on_and_the_box_with_it() {
        compose.setContent(screen)
        for ((edge, last) in listOf(905.dp to true, 70.dp to false)) {
            down("grip power")
            compose.onRoot().performTouchInput { repeat(20) { moveBy(Offset(0f, (if (last) 45.dp else (-45).dp).toPx())) } }
            compose.onRoot().performTouchInput { moveTo(Offset(300.dp.toPx(), edge.toPx())) }
            compose.mainClock.advanceTimeBy(5_000)
            up()
            assertEquals(Power, if (last) order().last() else order().first())
        }
    }

    @Test
    fun a_second_finger_takes_nothing() {
        compose.setContent(screen)
        down("grip power")
        move(0.dp, 130.dp)
        compose.onNodeWithTag("grip projection").performTouchInput {
            down(1, center)
            repeat(5) { moveBy(1, Offset(0f, 60f)) }
            up(1)
        }
        compose.onNodeWithTag("remove lights").performTouchInput {
            down(1, center)
            up(1)
        }
        up()
        assertEquals(listOf(Sound, Output, Power, Projection, Lights), order().take(5))
        assertEquals(1, saves)
    }

    @Test
    fun small_and_wide() {
        compose.setContent(screen)
        click("size sound")
        assertTrue(kept.one.isWide(Sound))
        assertTrue(wide("edit sound") > 380.dp)
        // Alone it keeps its half.
        assertTrue(wide("edit output") < 190.dp)
        compose.onNodeWithContentDescription("Make Sound small").performClick()
        compose.onNodeWithContentDescription("Make Output wide").performClick()
        compose.waitForIdle()
        assertFalse(kept.one.isWide(Sound))
        assertTrue(kept.one.isWide(Output))
        for (box in HomeBox.entries.filter { !it.canBeWide }) compose.onNodeWithTag("size ${box.id}").assertDoesNotExist()
    }

    @Test
    fun removed_ones_wait_at_the_top_and_come_back() {
        compose.setContent(screen)
        compose.onNodeWithTag("removed").assertDoesNotExist()
        // The part of the button outside the box.
        val corner = bounds("edit power")
        compose.onRoot().performTouchInput {
            down(Offset((corner.left - 6.dp).toPx(), (corner.top - 6.dp).toPx()))
            up()
        }
        compose.waitForIdle()
        assertFalse(Power in order())
        compose.onNodeWithContentDescription("Remove TV mode").performScrollTo().performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Removed. Tap to put back.").assertExists()
        compose.onNodeWithTag("edit tv").assertDoesNotExist()
        click("put back power")
        click("put back tv")
        assertEquals(HomeLayout.ONE, kept.one)
        compose.onNodeWithTag("removed").assertDoesNotExist()
    }

    @Test
    fun every_button_can_be_touched_on_48_dp() {
        compose.setContent(screen)
        val each = HomeBox.entries.flatMap { listOf("grip ${it.id}", "remove ${it.id}") } +
            HomeBox.entries.filter { it.canBeWide }.map { "size ${it.id}" }
        for (tag in each) {
            val at = bounds(tag)
            assertTrue("$tag $at", (at.right - at.left).value >= 47.9 && (at.bottom - at.top).value >= 47.9)
        }
    }

    @Test
    fun reset_can_be_undone_until_done() {
        val turning = StateRestorationTester(compose)
        turning.setContent(screen)
        compose.onNodeWithText("Reset").assertIsNotEnabled()
        click("remove power")
        val mine = kept.one
        compose.onNodeWithText("Reset").performClick()
        compose.waitForIdle()
        assertEquals(HomeLayout.ONE, kept.one)
        compose.onNodeWithText("Reset").assertDoesNotExist()
        // Also after the device was turned.
        turning.emulateSavedInstanceStateRestore()
        compose.onNodeWithText("Undo").performClick()
        compose.waitForIdle()
        assertEquals(mine, kept.one)
        compose.onNodeWithText("Reset").assertExists()
        compose.onNodeWithText("Done").performClick()
        assertEquals(1, left)
    }

    @Test
    fun back_is_done() {
        compose.setContent(screen)
        click("remove power")
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
        assertEquals(1, left)
        assertFalse(Power in order())
    }

    @Test
    fun a_screen_reader_can_do_all_of_it() {
        compose.setContent(screen)
        assertEquals(listOf("Move down", "Make small", "Remove"), actions(Power).map { it.label })
        assertEquals(listOf("Move up", "Move down", "Remove"), actions(Lights).map { it.label })
        assertEquals(listOf("Move up", "Remove"), actions(Gamepad).map { it.label })
        act(Power, "Move down")
        assertEquals(listOf(Sound, Output, Power), order().take(3))
        act(Power, "Move up")
        act(Power, "Make small")
        act(Timer, "Remove")
        assertFalse(kept.one.isWide(Power))
        assertFalse(Timer in order())
        val node = compose.onNodeWithTag("edit power").fetchSemanticsNode().config
        assertEquals(listOf("Power"), node.getOrNull(SemanticsProperties.ContentDescription))
        assertEquals("Small, 1 of 10", node.getOrNull(SemanticsProperties.StateDescription))
        // What is in the boxes is not there for it.
        for (name in listOf("Sleep", "Lock", "Speakers", "Apps ›")) compose.onNodeWithText(name).assertDoesNotExist()
        act(Gamepad, "Move up")
        // The page went to where it is now.
        assertTrue(bounds("edit gamepad").bottom <= 915.dp)
    }

    @Test
    fun a_keyboard_moves_the_box_that_has_the_focus() {
        // A key on a real keyboard ends the touch mode by itself.
        lateinit var mode: InputModeManager
        compose.setContent {
            mode = LocalInputModeManager.current
            screen()
        }
        compose.runOnUiThread { mode.requestInputMode(InputMode.Keyboard) }
        val power = compose.onNodeWithTag("edit power")
        power.requestFocus().assertIsFocused()
        power.performKeyInput { pressKey(Key.DirectionDown) }
        compose.waitForIdle()
        assertEquals(listOf(Sound, Output, Power), order().take(3))
        power.assertIsFocused()
        power.performKeyInput { pressKey(Key.DirectionUp) }
        compose.waitForIdle()
        assertEquals(HomeLayout.ONE, kept.one)
        // On to its own buttons and to the next box, never into the dead ones.
        val names = List(3) {
            compose.onNode(isFocused()).performKeyInput { pressKey(Key.Tab) }
            compose.waitForIdle()
            compose.onNode(isFocused()).fetchSemanticsNode().config.getOrNull(SemanticsProperties.ContentDescription)?.single()
        }
        assertEquals(setOf("Make Power small", "Remove Power", "Sound"), names.toSet())
        compose.onNodeWithTag("edit sound").requestFocus().performKeyInput { pressKey(Key.Delete) }
        compose.waitForIdle()
        assertFalse(Sound in order())
    }

    @Test
    fun what_the_pc_cannot_do_is_not_listed_and_keeps_its_place() {
        pc = full.copy(lights = null, tvMode = null)
        kept = HomeLayouts(HomeLayout.ONE.removed(Lights))
        compose.setContent(screen)
        for (box in listOf(Lights, TvMode)) compose.onNodeWithTag("edit ${box.id}").assertDoesNotExist()
        compose.onNodeWithTag("removed").assertDoesNotExist()
        act(Projection, "Move up")
        assertEquals(listOf(Power, Projection, Sound, Output, TvMode, PhoneSound), order().take(6))
        // Another PC.
        pc = full
        compose.waitForIdle()
        compose.onNodeWithTag("edit tv").assertExists()
        compose.onNodeWithTag("put back lights").assertExists()
    }

    @Test
    fun the_pc_goes_while_a_box_is_held_and_nothing_breaks() {
        compose.setContent(screen)
        down("grip output")
        move(0.dp, 100.dp)
        pc = null
        compose.waitForIdle()
        move(0.dp, 20.dp)
        up()
        assertEquals(HomeBox.entries.toSet(), order().toSet())
        // The very box that is held.
        pc = full
        compose.waitForIdle()
        val before = kept
        down("grip output")
        move(0.dp, 100.dp)
        pc = full.copy(outputs = emptyList())
        compose.waitForIdle()
        up()
        assertEquals(before, kept)
        compose.onNodeWithTag("gap").assertDoesNotExist()
        drag("grip power", 0.dp, 130.dp)
        assertFalse(before == kept)
    }

    @Test
    fun the_device_is_turned_while_a_box_is_held_and_nothing_breaks() {
        var turned by mutableStateOf(false)
        compose.setContent {
            val narrow = LocalWindowInfo.current
            val wide = remember { object : WindowInfo { override val isWindowFocused = true; override val containerSize = IntSize(1646, 768) } }
            CompositionLocalProvider(LocalWindowInfo provides if (turned) wide else narrow) { screen() }
        }
        click("remove timer")
        down("grip power")
        move(0.dp, 200.dp)
        turned = true
        compose.waitForIdle()
        // Let go by itself where it was; the other way round has an arrangement of its own.
        assertEquals(Sound, order().first())
        assertEquals(HomeLayout.TWO, kept.two)
        move(0.dp, 60.dp)
        up()
        assertEquals(HomeLayout.TWO, kept.two)
        compose.onNodeWithTag("removed").assertDoesNotExist()
        compose.onNodeWithText("Reset").assertIsNotEnabled()
        click("remove lights")
        assertFalse(Lights in order(0, kept.two))
        turned = false
        compose.waitForIdle()
        assertTrue(Lights in order())
        compose.onNodeWithTag("put back timer").assertExists()
        // What "Undo" brings back belongs to one width.
        val mine = kept
        compose.onNodeWithText("Reset").performClick()
        turned = true
        compose.waitForIdle()
        compose.onNodeWithText("Undo").assertDoesNotExist()
        compose.onNodeWithText("Reset").assertExists()
        turned = false
        compose.waitForIdle()
        compose.onNodeWithText("Undo").performClick()
        compose.waitForIdle()
        assertEquals(mine, kept)
    }

    @Test
    fun with_text_of_200_percent_and_from_right_to_left() {
        text = 2f
        rtl = true
        compose.setContent(screen)
        // The first of a row is on the right.
        assertTrue(bounds("edit sound").left > bounds("edit output").left)
        drag("grip sound", (-190).dp, 0.dp)
        assertEquals(listOf(Output, Sound), order().subList(1, 3))
        // Long names have their own row, as on Home.
        assertTrue(wide("edit apps") > 380.dp)
        for (box in listOf(Sound, Output)) {
            val (all, tool) = bounds("edit ${box.id}") to bounds("size ${box.id}")
            assertTrue(tool.left >= all.left && tool.right <= all.right)
        }
    }

    @Test
    @Config(qualifiers = "w1318dp-h824dp-xhdpi")
    fun on_a_tablet_boxes_go_between_left_and_right() {
        compose.setContent(screen)
        assertTrue(bounds("edit sound").left > 640.dp)
        drag("grip projection", 640.dp, (-60).dp)
        assertEquals(listOf(Power, Lights, TvMode, Timer), order(0, kept.two))
        assertTrue(Projection in order(1, kept.two))
        assertEquals("the narrow page has its own", HomeLayout.ONE, kept.one)
        act(Power, "Move to the second column")
        act(Power, "Move to the first column")
        assertEquals(Power, order(0, kept.two).first())
        // All to one side, and back into the empty one.
        for (box in order(0, kept.two)) act(box, "Move to the second column")
        assertEquals(emptyList<HomeBox>(), order(0, kept.two))
        compose.onNodeWithTag("grip gamepad").performScrollTo()
        drag("grip gamepad", 200.dp - bounds("grip gamepad").left, (-100).dp)
        assertEquals(listOf(Gamepad), order(0, kept.two))
    }
}
