package app.tether.phone

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import app.tether.phone.link.Command
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Phase
import app.tether.phone.link.TimerAction
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.theme.TetherTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** What a tap on the real home screen asks for. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class HomeScreenTest {
    @get:Rule val compose = createComposeRule()

    private val sent = mutableListOf<Command>()
    private var woken = 0
    private val notAChoice = SemanticsMatcher.keyNotDefined(SemanticsProperties.Selected)

    private fun show(phase: Phase) {
        val ui = homeUi(LinkUi(phase, "My-PC", SampleState.takeIf { phase == Phase.Online }, SampleState))
        compose.setContent {
            TetherTheme(dark = true) { HomeScreen(ui, HomeActions(wake = { woken++ }, run = { sent += it })) }
        }
    }

    @Test
    fun shut_down_asks_first_and_cancel_sends_nothing() {
        show(Phase.Online)
        compose.onAllNodesWithText("Shut down")[0].performClick()
        compose.onNodeWithText("Shut down My-PC?").assertExists()
        compose.onNodeWithText("Cancel").performClick()
        compose.waitForIdle()
        assertEquals(emptyList<Command>(), sent)

        compose.onAllNodesWithText("Shut down")[0].performClick()
        assertEquals(emptyList<Command>(), sent)
        compose.onNodeWithTag("confirm").performClick()
        compose.waitForIdle()
        assertEquals(listOf<Command>(Command.ShutDown), sent)
    }

    @Test
    fun restart_asks_and_sleep_and_lock_do_not() {
        show(Phase.Online)
        compose.onNodeWithText("Restart").performClick()
        compose.onNodeWithText("Restart My-PC?").assertExists()
        compose.onNodeWithText("Cancel").performClick()
        compose.waitForIdle()
        compose.onAllNodesWithText("Sleep")[0].performClick()
        compose.onNodeWithText("Lock").performClick()
        compose.waitForIdle()
        assertEquals(listOf(Command.Sleep, Command.Lock), sent)
    }

    @Test
    fun switches_tiles_and_timer_send_their_commands() {
        show(Phase.Online)
        compose.onNodeWithTag("Lights").performScrollTo().performClick()
        compose.onNodeWithTag("TV mode").performClick()
        compose.onNodeWithText("Headphones").performScrollTo().performClick()
        compose.onNodeWithText("2 hours").performScrollTo().performClick()
        compose.onNodeWithTag("then Shut down").performScrollTo().performClick()
        compose.onNodeWithText("Start timer").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(
            listOf(
                Command.SetLights(false),
                Command.SetTvMode(true),
                Command.SetOutput("headphones"),
                Command.StartTimer(120, TimerAction.ShutDown),
            ),
            sent,
        )
    }

    @Test
    fun a_pc_that_is_off_only_takes_wake() {
        show(Phase.Off)
        compose.onNodeWithText("Lock").performClick()
        compose.onNodeWithText("Restart").performClick()
        compose.onNodeWithText("Start timer").performScrollTo().performClick()
        compose.onNodeWithText("Wake").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(emptyList<Command>(), sent)
        assertEquals(1, woken)
    }

    /** The power buttons as they stand, from left to right. */
    private fun power() = listOf("Wake", "Shut down", "Sleep", "Restart", "Lock").flatMap { label ->
        compose.onAllNodes(hasText(label) and hasClickAction() and notAChoice).fetchSemanticsNodes()
            .map { label to it.boundsInRoot }
    }.sortedBy { it.second.left }.also { all ->
        assertEquals("all in one row", 1, all.map { it.second.top }.distinct().size)
        // A row that five do not fill evenly gives some of them one pixel more.
        val widths = all.map { it.second.width }
        assertEquals("all as wide", widths.max(), widths.min(), 1.1f)
    }.map { it.first }

    @Test
    fun the_first_of_four_is_shut_down_while_the_pc_is_on_and_wake_otherwise() {
        var phase by mutableStateOf(Phase.Online)
        compose.setContent {
            val link = LinkUi(phase, "My-PC", SampleState.takeIf { phase == Phase.Online }, SampleState)
            TetherTheme(dark = true) { HomeScreen(homeUi(link), HomeActions(wake = { woken++ }, run = { sent += it })) }
        }
        Phase.entries.forEach {
            phase = it
            compose.waitForIdle()
            val first = if (it == Phase.Online) "Shut down" else "Wake"
            assertEquals("$it", listOf(first, "Sleep", "Restart", "Lock"), power())
        }
        // Where waking cannot work the button is dead.
        phase = Phase.NoNetwork
        compose.onNodeWithText("Wake").assertIsNotEnabled().performClick()
        assertEquals(0, woken)
        // While connecting it is not.
        phase = Phase.Connecting
        compose.onNodeWithText("Wake").assertIsEnabled().performClick()
        assertEquals(1, woken)
        assertEquals(emptyList<Command>(), sent)
    }

    @Test
    fun a_finger_already_down_never_presses_the_button_that_came_under_it() {
        var phase by mutableStateOf(Phase.Off)
        compose.setContent {
            val link = LinkUi(phase, "My-PC", SampleState.takeIf { phase == Phase.Online }, SampleState)
            TetherTheme(dark = true) { HomeScreen(homeUi(link), HomeActions(wake = { woken++ }, run = { sent += it })) }
        }
        val place = compose.onNodeWithText("Wake").fetchSemanticsNode().boundsInRoot.center
        fun changedUnderTheFinger(to: Phase) {
            compose.onRoot().performTouchInput { down(place) }
            compose.waitForIdle()
            phase = to
            compose.waitForIdle()
            compose.onRoot().performTouchInput { up() }
            compose.waitForIdle()
        }
        changedUnderTheFinger(Phase.Online)
        compose.onNodeWithText("Shut down My-PC?").assertDoesNotExist()
        changedUnderTheFinger(Phase.Off)
        assertEquals(0, woken)
        // A new press there asks first, as ever.
        phase = Phase.Online
        compose.waitForIdle()
        compose.onRoot().performTouchInput { click(place) }
        compose.onNodeWithText("Shut down My-PC?").assertExists()
        assertEquals(emptyList<Command>(), sent)
    }
}
