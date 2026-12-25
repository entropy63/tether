package app.tether.phone

import androidx.activity.ComponentActivity
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.AudioOutput
import app.tether.phone.link.Command
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.link.TvLights
import app.tether.phone.link.TvScreen
import app.tether.phone.link.TvSettings
import app.tether.phone.link.TvSound
import app.tether.phone.ui.home.HomeActions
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

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w384dp-h824dp-xhdpi")
class TvOptionsTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val sent = mutableListOf<Command>()
    private val speakers = AudioOutput("a", "Speakers", true)
    private val pc = PcState(tvMode = false, lights = true, outputs = listOf(speakers), tvSettings = TvSettings())

    private fun show(state: PcState) {
        compose.setContent {
            TetherTheme(dark = true) {
                HomeScreen(homeUi(LinkUi(Phase.Online, "Ali-PC", state, state)), HomeActions(run = { sent += it }))
            }
        }
    }

    private fun open() {
        compose.onNodeWithTag("TV mode options").performScrollTo().performClick()
        compose.waitForIdle()
    }

    private fun pick(text: String) {
        compose.onNodeWithText(text).performScrollTo().performClick()
        compose.waitForIdle()
    }

    @Test
    fun each_choice_is_sent_with_the_other_two_unchanged() {
        show(pc)
        open()
        pick("Extend")
        // The first "Don't change" is the screen's, the second the lights'.
        compose.onAllNodesWithText("Don't change")[1].performScrollTo().performClick()
        compose.waitForIdle()
        // The output is named on the home page behind the sheet too.
        compose.onAllNodesWithText("Speakers")[1].performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(
            listOf(
                TvSettings(screen = TvScreen.Extend),
                TvSettings(lights = TvLights.Keep),
                TvSettings(sound = TvSound("a", "Speakers")),
            ).map { Command.SetTvSettings(it).json() },
            sent.map { it.json() },
        )
    }

    @Test
    fun the_tap_on_the_tile_still_switches_and_does_not_open_the_options() {
        show(pc)
        compose.onNodeWithTag("TV mode").performScrollTo().performClick()
        assertEquals(listOf<Command>(Command.SetTvMode(true)), sent)
        compose.onNodeWithText("Let Windows decide").assertDoesNotExist()
    }

    @Test
    fun an_older_pc_shows_no_options() {
        show(pc.copy(tvSettings = null))
        compose.onNodeWithTag("TV mode options").assertDoesNotExist()
    }

    @Test
    fun a_chosen_output_that_is_away_stays_marked_and_a_missing_sound_is_said() {
        show(pc.copy(tvSettings = TvSettings(sound = TvSound("tv", "Living room TV")), tvSoundMissing = true))
        compose.onNodeWithText("Sound not found").assertExists()
        open()
        compose.onNodeWithText("Living room TV (not connected)").assertExists()
        compose.onNodeWithText("The chosen sound output did not appear.").assertExists()
    }

    @Test
    fun what_the_pc_sends_is_read_and_remembered() {
        val json = """{"tv_mode":true,"tv_settings":{"screen":"duplicate","lights":"color",""" +
            """"sound":{"id":"x","name":"TV"}},"tv_note":"sound_missing","audio_watch":true}"""
        val read = (Answers.state("""{"ok":$json}""") as Answer.Ok).value
        assertEquals(TvSettings(TvScreen.Duplicate, TvLights.Color, TvSound("x", "TV")), read.tvSettings)
        assertTrue(read.tvSoundMissing && read.audioWatch)
        assertEquals(read, (Answers.state("""{"ok":${read.toJson()}}""") as Answer.Ok).value)
        assertEquals(
            """{"do":"set_tv_settings","screen":"second_only","lights":"off","sound":null}""",
            Command.SetTvSettings(TvSettings()).json(),
        )
    }
}
