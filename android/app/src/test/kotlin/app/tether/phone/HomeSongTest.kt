package app.tether.phone

import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import app.tether.phone.link.Command
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Mic
import app.tether.phone.link.Phase
import app.tether.phone.link.SongUi
import app.tether.phone.link.coverOf
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.home.EditHomeScreen
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeBox
import app.tether.phone.ui.home.HomeLayouts
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LightColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherColors
import app.tether.phone.ui.theme.TetherTheme
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The song in the Sound box of Home, however Home is arranged. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class HomeSongTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val state = SampleState.copy(apps = true, gamepad = true, mixer = true, mic = Mic(80, false), song = true)
    private val ferry = SongUi(Ferry, 0, coverOf(javaClass.classLoader!!.getResourceAsStream("song/ferry.jpg")!!.readBytes()))
    private val sent = mutableListOf<Command>()

    private var song by mutableStateOf<SongUi?>(ferry)
    private var layouts by mutableStateOf(HomeLayouts())
    private var editing by mutableStateOf(false)
    private var colors: TetherColors by mutableStateOf(DarkColors)

    private fun wide(on: Boolean) {
        layouts = HomeLayouts().run { copy(one.resized(HomeBox.Sound, on), two.resized(HomeBox.Sound, on)) }
    }

    private fun start() = compose.setContent {
        val ui = homeUi(LinkUi(Phase.Online, "My-PC", state, state))
        TetherTheme(colors) {
            Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                if (editing) EditHomeScreen(ui, layouts, { layouts = layouts.with(it) }, {}, song = song)
                else WithBottomBar(Tab.Home, {}) {
                    HomeScreen(ui, HomeActions(run = { sent += it }), layouts = layouts, song = song)
                }
            }
        }
    }

    @Test
    fun the_box_shows_the_song_in_the_size_it_has_and_is_as_before_without_one() {
        start()
        compose.onNodeWithTag("song-small").assertExists()
        wide(true)
        compose.onNodeWithTag("song-small").assertDoesNotExist()
        compose.onNodeWithTag("song-wide").assertExists()
        compose.onNodeWithContentDescription("Previous track").performClick()
        compose.onNodeWithContentDescription("Pause").performClick()
        assertEquals(listOf(Command.PreviousTrack, Command.PlayPause), sent)
        song = null
        compose.onNodeWithTag("song-wide").assertDoesNotExist()
        compose.onNodeWithContentDescription("Play or pause").assertExists()
        compose.onAllNodesWithContentDescription("Previous track").assertCountEquals(0)
    }

    @Test
    fun a_box_taken_off_home_shows_no_song() {
        start()
        assertTrue(layouts.one.shows(HomeBox.Sound))
        layouts = HomeLayouts().run { copy(one.removed(HomeBox.Sound), two.removed(HomeBox.Sound)) }
        assertFalse(layouts.one.shows(HomeBox.Sound))
        compose.onNodeWithTag("song-small").assertDoesNotExist()
    }

    private fun shots(name: String) {
        start()
        listOf("dark" to DarkColors, "light" to LightColors, "black" to BlackColors).forEach { (theme, its) ->
            colors = its
            for (size in listOf("small", "wide")) for (page in listOf("home", "edit")) {
                wide(size == "wide")
                editing = page == "edit"
                compose.waitForIdle()
                captureScreenRoboImage("${System.getProperty("tether.shots")}/song-home-$name-$size-$page-$theme.png")
            }
        }
    }

    @Test fun phone() = shots("phone")

    @Test
    @Config(qualifiers = "w1318dp-h824dp-xhdpi")
    fun tablet() = shots("tablet")
}
