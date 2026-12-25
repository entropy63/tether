package app.tether.phone

import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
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

    private fun show(phase: Phase) {
        val ui = homeUi(LinkUi(phase, "Ali-PC", SampleState.takeIf { phase == Phase.Online }, SampleState))
        compose.setContent {
            TetherTheme(dark = true) { HomeScreen(ui, HomeActions(wake = { woken++ }, run = { sent += it })) }
        }
    }

    @Test
    fun shut_down_asks_first_and_cancel_sends_nothing() {
        show(Phase.Online)
        compose.onAllNodesWithText("Shut down")[0].performClick()
        compose.onNodeWithText("Shut down Ali-PC?").assertExists()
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
        compose.onNodeWithText("Restart Ali-PC?").assertExists()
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
        compose.onAllNodesWithText("Shut down")[0].performClick()
        compose.onNodeWithText("Start timer").performScrollTo().performClick()
        compose.onNodeWithText("Wake").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(emptyList<Command>(), sent)
        assertEquals(1, woken)
    }
}
