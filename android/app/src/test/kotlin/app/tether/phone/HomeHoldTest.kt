package app.tether.phone

import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import app.tether.phone.link.Command
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Mic
import app.tether.phone.link.Phase
import app.tether.phone.link.Projection
import app.tether.phone.link.TimerAction
import app.tether.phone.ui.home.EditHomeScreen
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeBox
import app.tether.phone.ui.home.HomeLayout
import app.tether.phone.ui.home.HomeLayouts
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.theme.TetherTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The boxes in both sizes: what they do on Home, what holding them does, and that they are dead on "Edit Home". */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h2400dp-xhdpi")
class HomeHoldTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val full = SampleState.copy(downloads = true, apps = true, gamepad = true, mixer = true, mic = Mic(80, false))
    private val sent = mutableListOf<Command>()
    private val opened = mutableListOf<String>()
    private val small = HomeLayouts(HomeBox.entries.fold(HomeLayout.ONE) { it, box -> it.resized(box, false) })
    private val wide = HomeLayouts(HomeBox.entries.fold(HomeLayout.ONE) { it, box -> it.resized(box, true) })

    private fun ui(phase: Phase) = homeUi(LinkUi(phase, "My-PC", full.takeIf { phase == Phase.Online }, full))

    private fun home(layouts: HomeLayouts = HomeLayouts()) = compose.setContent {
        TetherTheme(dark = true) {
            HomeScreen(
                ui(Phase.Online),
                HomeActions(
                    wake = { opened += "wake" }, run = { sent += it }, mixer = { opened += "mixer" },
                    apps = { opened += "apps" }, gamepad = { opened += "pad" }, edit = { opened += "edit" },
                ),
                layouts = layouts,
            )
        }
    }

    /** "Edit Home" is given no way to the PC at all; and no spot of a box even opens something. */
    @Test
    fun no_box_does_anything_while_editing() {
        var layouts by mutableStateOf(small)
        var phase by mutableStateOf(Phase.Online)
        val saved = mutableListOf<HomeLayout>()
        compose.setContent {
            TetherTheme(dark = true) { EditHomeScreen(ui(phase), layouts, { saved += it }, { opened += "done" }) }
        }
        for ((now, each) in listOf(Phase.Online to small, Phase.Online to wide, Phase.Off to small, Phase.Off to wide)) {
            phase = now
            layouts = each
            compose.waitForIdle()
            for (box in HomeBox.entries) {
                val at = compose.onNodeWithTag("edit ${box.id}").fetchSemanticsNode().boundsInRoot
                val tool = compose.onNodeWithTag("grip ${box.id}").fetchSemanticsNode().boundsInRoot
                val minus = compose.onNodeWithTag("remove ${box.id}").fetchSemanticsNode().boundsInRoot
                compose.onRoot().performTouchInput {
                    var y = at.top + 8f
                    while (y < at.bottom) {
                        var x = at.left + 8f
                        while (x < at.right) {
                            val spot = Offset(x, y)
                            // All but its two buttons and those of the next box, which are alive.
                            if (!minus.contains(spot) && x < tool.left - 4f && y < at.bottom - 20f) {
                                down(spot)
                                up()
                            }
                            x += 40f
                        }
                        y += 30f
                    }
                }
                compose.waitForIdle()
                assertEquals("${box.id}: no sheet", 1, compose.onAllNodes(isRoot()).fetchSemanticsNodes().size)
            }
        }
        // Nor is there anything in them for a screen reader to press.
        for (name in listOf("Mute", "Play or pause", "Next track")) compose.onNodeWithContentDescription(name).assertDoesNotExist()
        for (tag in listOf("Lights", "TV mode", "mic", "mixer", "open an app", "small Timer")) compose.onNodeWithTag(tag).assertDoesNotExist()
        assertEquals(emptyList<HomeLayout>(), saved)
        assertEquals(emptyList<String>(), opened)
    }

    private fun hold(at: Offset, moved: Offset = Offset.Zero) {
        compose.onRoot().performTouchInput { down(at) }
        compose.mainClock.advanceTimeBy(800)
        if (moved != Offset.Zero) compose.onRoot().performTouchInput { repeat(5) { moveBy(moved / 5f) } }
        compose.onRoot().performTouchInput { up() }
        compose.waitForIdle()
    }

    private fun middle(text: String) = compose.onAllNodesWithText(text)[0].fetchSemanticsNode().boundsInRoot.center

    @Test
    fun holding_a_title_or_an_empty_part_opens_edit_home() {
        home()
        hold(middle("Power"))
        assertEquals(listOf("edit"), opened)
        // Under the two outputs there is nothing.
        val outputs = compose.onNodeWithTag("outputs").fetchSemanticsNode().boundsInRoot
        hold(Offset(outputs.center.x, outputs.bottom - 12f))
        assertEquals(listOf("edit", "edit"), opened)
        // A tap there does nothing, and neither does a finger that goes on.
        val title = middle("Power")
        compose.onRoot().performTouchInput {
            down(title)
            up()
        }
        compose.onRoot().performTouchInput {
            down(title)
            moveBy(Offset(0f, 90f))
        }
        compose.mainClock.advanceTimeBy(900)
        compose.onRoot().performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(2, opened.size)
        assertEquals(emptyList<Command>(), sent)
    }

    @Test
    fun a_button_that_is_held_is_not_pressed() {
        home()
        val names = listOf(
            "Sleep", "Lock", "Restart", "Shut down", "Headphones", "Duplicate", "Start timer", "Open an app", "Mic on", "Apps ›",
        )
        for (name in names) hold(middle(name))
        hold(compose.onNodeWithTag("Lights").fetchSemanticsNode().boundsInRoot.center)
        hold(compose.onNodeWithContentDescription("Play or pause").fetchSemanticsNode().boundsInRoot.center)
        assertEquals(emptyList<Command>(), sent)
        assertEquals(emptyList<String>(), opened)
        compose.onNodeWithText("Restart My-PC?").assertDoesNotExist()
        // A tap still does, and so does a slow hand on the volume.
        compose.onNodeWithText("Lock").performClick()
        val volume = compose.onNodeWithContentDescription("Volume").fetchSemanticsNode().boundsInRoot
        hold(volume.center, Offset(volume.width / 4, 0f))
        assertEquals(Command.Lock, sent[0])
        assertEquals("$sent", 2, sent.size)
        assertTrue("$sent", sent[1] is Command.SetVolume)
    }

    @Test
    fun the_small_boxes_do_what_the_wide_ones_do() {
        home(small)
        compose.onNodeWithTag("Pause phone sound").performClick()
        compose.onNodeWithTag("small Projection").performClick()
        compose.onNodeWithText("Second screen only").performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("small Timer").performClick()
        compose.onNodeWithText("2 hours").performClick()
        compose.onNodeWithText("Start timer").performClick()
        compose.waitForIdle()
        assertEquals(
            listOf(
                Command.SetPhoneAudioPaused(true), Command.SetProjection(Projection.SecondOnly),
                Command.StartTimer(120, TimerAction.Sleep),
            ),
            sent,
        )
        compose.onNodeWithText("Start timer").assertDoesNotExist()
        // Two and two.
        val (lock, sleep) = middle("Lock") to middle("Sleep")
        assertTrue(lock.y > sleep.y && lock.x == sleep.x)
    }

    @Test
    fun the_wide_sound_box_and_the_wide_outputs() {
        home(wide)
        compose.onNodeWithContentDescription("Next track").performClick()
        compose.onNodeWithContentDescription("Mic on").performClick()
        compose.onNodeWithTag("mixer").performClick()
        compose.onNodeWithText("Headphones").performClick()
        assertEquals(listOf(Command.NextTrack, Command.SetMicMuted(true), Command.SetOutput("headphones")), sent)
        assertEquals(listOf("mixer"), opened)
        val speakers = compose.onNodeWithText("Speakers").getUnclippedBoundsInRoot()
        assertEquals(speakers.top, compose.onNodeWithText("Headphones").getUnclippedBoundsInRoot().top)
    }

    @Test
    fun with_no_box_left_home_says_how_to_get_them_back() {
        home(HomeLayouts(HomeBox.entries.fold(HomeLayout.ONE) { it, box -> it.removed(box) }))
        compose.onNodeWithText("Power").assertDoesNotExist()
        compose.onNodeWithText("Edit Home").performClick()
        assertEquals(listOf("edit"), opened)
    }
}
