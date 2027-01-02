package app.tether.phone

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import app.tether.phone.link.Answers
import app.tether.phone.link.Command
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeBox
import app.tether.phone.ui.home.HomeLayout
import app.tether.phone.ui.home.HomeLayouts
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.theme.TetherTheme
import app.tether.phone.widget.WidgetButton
import app.tether.phone.widget.WidgetButtons
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** The PC's monitors made black from here: the button on Home, the widget's, and what is remembered. */
@RunWith(RobolectricTestRunner::class)
class BlackScreensTest {
    @get:Rule val compose = createComposeRule()

    private val sent = mutableListOf<Command>()
    private var link by mutableStateOf(LinkUi())

    private fun pc(black: Boolean?, phase: Phase = Phase.Online) {
        val state = SampleState.copy(black = black)
        link = LinkUi(phase, "My-PC", state.takeIf { phase == Phase.Online }, state)
        compose.waitForIdle()
    }

    private fun show(layouts: HomeLayouts = HomeLayouts()) = compose.setContent {
        TetherTheme(dark = true) { HomeScreen(homeUi(link), HomeActions(run = { sent += it }), layouts = layouts) }
    }

    private fun says(words: String) = SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, words)

    private fun pressed() {
        show()
        pc(black = false)
        compose.onNodeWithText("Black screens").assertIsEnabled().performClick()
        // No question first, and it changes only once the PC says so: Esc there ends it too.
        assertEquals(listOf<Command>(Command.SetBlack(true)), sent)
        pc(black = true)
        compose.onNodeWithText("Black screens").assertDoesNotExist()
        compose.onNodeWithText("Show screens").assert(says("The PC's screens are black")).performClick()
        assertEquals(listOf<Command>(Command.SetBlack(true), Command.SetBlack(false)), sent)
        pc(black = false)
        compose.onNodeWithText("Black screens").assertIsEnabled()
    }

    @Test
    fun one_press_makes_them_black_and_the_next_shows_them() = pressed()

    @Test
    fun it_cannot_be_pressed_while_the_pc_is_away_or_too_old() {
        show()
        // Black as it was last seen: nobody knows whether it still is.
        pc(black = true, phase = Phase.Off)
        compose.onNodeWithText("Black screens").assertIsNotEnabled().performClick()
        pc(black = null)
        compose.onNodeWithText("Black screens").assertIsNotEnabled()
            .assert(says("Needs a newer Tether on the PC")).performClick()
        assertEquals(emptyList<Command>(), sent)
    }

    @Test
    fun the_four_stay_where_they_are_in_the_small_box_and_it_has_a_row_of_its_own() {
        show(HomeLayouts(one = HomeLayout.ONE.resized(HomeBox.Power, wide = false)))
        pc(black = false)
        fun at(label: String) = compose.onAllNodesWithText(label)[0].fetchSemanticsNode().boundsInRoot
        val (sleep, restart, lock, black) = listOf("Sleep", "Restart", "Lock", "Black screens").map(::at)
        assertEquals(restart.left, black.left, 1f)
        assertEquals(sleep.right, black.right, 1f)
        assertTrue(sleep.bottom <= lock.top && lock.bottom <= black.top)
        assertTrue("48 dp", black.height >= 48 * compose.density.density - 1)
    }

    @Test
    fun what_is_remembered_says_nothing_for_an_older_pc() {
        assertFalse("black" in PcState().toJson())
        for (each in listOf(true, false)) assertEquals(each, Answers.storedState(PcState(black = each).toJson())!!.black)
        assertNull(Answers.storedState(PcState().toJson())!!.black)
    }

    @Test
    fun the_widget_shows_it_filled_while_they_are_black() {
        assertTrue(WidgetButtons.isOn(WidgetButton.Black, SampleState.copy(black = true)))
        assertFalse(WidgetButtons.isOn(WidgetButton.Black, SampleState.copy(black = false)))
        assertFalse(WidgetButtons.isOn(WidgetButton.Black, null))
        assertEquals("Show screens", WidgetButtons.label(WidgetButton.Black, SampleState.copy(black = true)))
        assertEquals("Black screens", WidgetButtons.label(WidgetButton.Black, null))
    }
}
