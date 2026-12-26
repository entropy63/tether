package app.tether.phone

import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import app.tether.phone.link.Command
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Mic
import app.tether.phone.link.MixerApp
import app.tether.phone.link.MixerUi
import app.tether.phone.link.Phase
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.MixerContent
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.home.micUi
import app.tether.phone.ui.theme.TetherTheme
import kotlin.math.roundToInt
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The PC's microphone: the button on the home page and the row above the apps. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class MicTest {
    @get:Rule val compose = createComposeRule()

    private val sent = mutableListOf<Command>()
    /** Sent without a word if the PC says no. */
    private val quietly = mutableListOf<Command>()
    private var link by mutableStateOf(pc(null))

    private fun pc(mic: Mic?, phase: Phase = Phase.Online, at: Long = 0): LinkUi {
        val state = SampleState.copy(mic = mic, mixer = true)
        return LinkUi(phase, "My-PC", state.takeIf { phase == Phase.Online }, state, stateAt = at)
    }

    private fun home() = compose.setContent {
        TetherTheme(dark = true) { HomeScreen(homeUi(link), HomeActions(run = { sent += it })) }
    }

    private val on = Mic(70, muted = false)
    private val muted = Mic(70, muted = true)

    @Test
    fun a_pc_that_tells_of_no_microphone_has_no_button() {
        home()
        compose.onNodeWithTag("mic").assertDoesNotExist()
        link = LinkUi(Phase.Off, "My-PC", null, null)
        compose.onNodeWithTag("mic").assertDoesNotExist()
        // It had one when it was last seen, and has none now.
        link = pc(null).copy(lastState = SampleState.copy(mic = on))
        compose.onNodeWithTag("mic").assertDoesNotExist()
    }

    @Test
    fun the_button_says_what_it_is_and_changes_it() {
        link = pc(on)
        home()
        compose.onNodeWithTag("mic").assertTextEquals("Mic on").performClick()
        assertEquals(listOf<Command>(Command.SetMicMuted(true)), sent)
        // Only the PC's word changes what it says.
        compose.onNodeWithTag("mic").assertTextEquals("Mic on")
        link = pc(muted)
        compose.onNodeWithTag("mic").assertTextEquals("Mic muted").performClick()
        assertEquals(listOf<Command>(Command.SetMicMuted(true), Command.SetMicMuted(false)), sent)
    }

    @Test
    fun out_of_reach_it_stays_but_says_nothing_that_may_be_old() {
        link = pc(muted, Phase.Off)
        home()
        compose.onNodeWithTag("mic").assertTextEquals("Mic").assertIsNotEnabled().performClick()
        assertEquals(emptyList<Command>(), sent)
    }

    private var ui by mutableStateOf(MixerUi())

    private fun sheet(notice: String? = null) = compose.setContent {
        TetherTheme(dark = true) {
            Column { MixerContent("My-PC", ui, { quietly += it }, micUi(link), { sent += it }, notice) }
        }
    }

    private val spotify = MixerApp("a1", "Spotify", 80, playing = true)

    @Test
    fun the_row_stands_above_the_apps_and_sends_both_commands() {
        link = pc(on)
        ui = MixerUi(listOf(spotify), 1)
        sheet()
        fun top(text: String) = compose.onNodeWithText(text).fetchSemanticsNode().boundsInRoot.top
        assertTrue(top("App volume") < top("Microphone") && top("Microphone") < top("Spotify"))
        compose.onNodeWithText("On · 70%").assertIsDisplayed()
        compose.onNodeWithContentDescription("Mute Microphone").performClick()
        // A refusal is said, so this one does not go quietly; a level does, as an app's.
        assertEquals(listOf<Command>(Command.SetMicMuted(true)), sent)
        assertEquals(emptyList<Command>(), quietly)
        compose.onNodeWithContentDescription("Microphone volume")
            .performSemanticsAction(SemanticsActions.SetProgress) { it(40f) }
        assertEquals(listOf<Command>(Command.SetMicVolume(40)), quietly)
        link = pc(muted)
        compose.onNodeWithText("Muted · 70%").assertIsDisplayed()
        compose.onNodeWithContentDescription("Unmute Microphone").performClick()
        assertEquals(Command.SetMicMuted(false), sent.last())
        assertEquals(2, sent.size)
        assertEquals(1, quietly.size)
    }

    @Test
    fun the_row_is_there_without_a_list_of_apps_and_not_without_a_microphone() {
        link = pc(on)
        sheet()
        listOf(MixerUi() to "Asking the PC…", MixerUi(emptyList(), 1) to "Nothing on the PC is using sound.").forEach {
            ui = it.first
            compose.onNodeWithText(it.second).assertIsDisplayed()
            compose.onNodeWithText("Microphone").assertIsDisplayed()
        }
        link = pc(null)
        compose.onNodeWithText("Microphone").assertDoesNotExist()
        // Out of reach it is dead, and does not say what may be old.
        link = pc(muted, Phase.Off)
        compose.onNodeWithText("— · 70%").assertIsDisplayed()
        compose.onNodeWithContentDescription("Mute Microphone").performClick()
        assertEquals(emptyList<Command>(), sent)
    }

    @Test
    fun the_menu_says_why_nothing_changed() {
        link = pc(muted)
        sheet("The PC could not do that.")
        compose.onNodeWithText("The PC could not do that.").assertIsDisplayed().assert(spoken)
    }

    /** Read out when it appears, without a finger on it. */
    private val spoken = SemanticsMatcher.expectValue(SemanticsProperties.LiveRegion, LiveRegionMode.Polite)

    @Test
    fun home_reads_out_why_nothing_changed() {
        compose.setContent {
            TetherTheme(dark = true) { HomeScreen(homeUi(link), HomeActions(), notice = "The PC could not do that.") }
        }
        compose.onNodeWithText("The PC could not do that.").assertIsDisplayed().assert(spoken)
    }

    @Test
    fun a_refused_volume_goes_back_to_what_it_is() {
        fun pc(volume: Int, at: Long) = SampleState.copy(volume = volume).let { LinkUi(Phase.Online, "My-PC", it, it, stateAt = at) }
        link = pc(50, at = 1)
        home()
        val slider = compose.onNodeWithContentDescription("Volume")
        slider.performTouchInput {
            down(Offset(width * 0.5f, height / 2f))
            moveBy(Offset(width * 0.1f, 0f))
            moveBy(Offset(width * 0.1f, 0f))
        }
        compose.waitForIdle()
        val held = shown("Volume")
        assertTrue("$held", held > 60)
        // Not from under a finger.
        link = pc(50, at = 2)
        compose.waitForIdle()
        assertEquals(held, shown("Volume"))
        slider.performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(listOf<Command>(Command.SetVolume(held)), sent)
        assertEquals(held, shown("Volume"))
        link = pc(50, at = 3)
        compose.waitForIdle()
        assertEquals(50, shown("Volume"))
    }

    @Test
    fun a_refused_app_volume_goes_back_though_the_list_does_not_come_again() {
        var failures by mutableStateOf(0)
        var at by mutableStateOf(1L)
        val ui = MixerUi(listOf(MixerApp("a1", "Spotify", 50)), rev = 7)
        compose.setContent {
            TetherTheme(dark = true) {
                Column { MixerContent("My-PC", ui, { quietly += it }, micUi(pc(on, at = at)), failures = failures) }
            }
        }
        compose.onNodeWithContentDescription("Spotify volume").performSemanticsAction(SemanticsActions.SetProgress) { it(70f) }
        assertEquals(listOf<Command>(Command.SetAppVolume("a1", 70)), quietly)
        // Home's state says nothing of the apps: an accepted level must not jump back until the list has it.
        at = 2
        compose.waitForIdle()
        assertEquals(70, shown("Spotify volume"))
        failures++
        compose.waitForIdle()
        assertEquals(50, shown("Spotify volume"))
    }

    private fun shown(slider: String = "Microphone volume") = compose.onNodeWithContentDescription(slider).fetchSemanticsNode()
        .config[SemanticsProperties.ProgressBarRangeInfo].current.roundToInt()

    @Test
    fun an_open_menu_follows_the_pc_but_not_under_a_finger() {
        link = pc(on)
        sheet()
        link = pc(Mic(30, muted = true), at = 1)
        compose.onNodeWithText("Muted · 30%").assertIsDisplayed()
        assertEquals(30, shown())

        val slider = compose.onNodeWithContentDescription("Microphone volume")
        slider.performTouchInput {
            down(Offset(width * 0.3f, height / 2f))
            moveBy(Offset(width * 0.2f, 0f))
            moveBy(Offset(width * 0.1f, 0f))
        }
        compose.waitForIdle()
        val held = shown()
        assertTrue("$held", held > 45)
        assertEquals("nothing is sent before the finger lifts", emptyList<Command>(), quietly)
        // The PC is looked at every three seconds, also while the finger is down.
        link = pc(Mic(30, muted = true), at = 2)
        compose.waitForIdle()
        assertEquals(held, shown())
        slider.performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(listOf<Command>(Command.SetMicVolume(held)), quietly)
        // The PC said no: it is where it was.
        link = pc(Mic(30, muted = true), at = 3)
        compose.waitForIdle()
        assertEquals(30, shown())
    }

    @Test
    fun a_pc_that_goes_away_under_a_finger_leaves_nothing_stuck() {
        link = pc(on)
        sheet()
        val slider = compose.onNodeWithContentDescription("Microphone volume")
        slider.performTouchInput {
            down(Offset(width * 0.3f, height / 2f))
            moveBy(Offset(width * 0.2f, 0f))
            moveBy(Offset(width * 0.1f, 0f))
        }
        link = pc(on, Phase.Off)
        compose.waitForIdle()
        slider.performTouchInput { up() }
        link = pc(Mic(20, muted = false), at = 5)
        compose.waitForIdle()
        assertEquals(20, shown())
    }
}
