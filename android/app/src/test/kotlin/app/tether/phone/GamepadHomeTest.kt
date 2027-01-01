package app.tether.phone

import android.content.pm.ActivityInfo
import android.os.Looper
import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import app.tether.phone.clip.SyncStatus
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcRepository
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.ui.AppRoot
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.TetherTheme
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The way in: a tile at the end of Home, as long as the PC knows the gamepad. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class GamepadHomeTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val both = SampleState.copy(apps = true, gamepad = true)
    private fun apps() = compose.onNodeWithTag("open an app")
    private fun pad() = compose.onNodeWithTag("gamepad tile")

    @Composable
    private fun Home(state: PcState?, last: PcState? = state, actions: HomeActions = HomeActions()) =
        Box(Modifier.background(LocalColors.current.window)) {
            WithBottomBar(Tab.Home, {}) {
                HomeScreen(homeUi(LinkUi(if (state == null) Phase.Off else Phase.Online, "My-PC", state, last)), actions)
            }
        }

    private fun toEnd() {
        compose.onNode(hasScrollAction()).performSemanticsAction(SemanticsActions.ScrollBy) { val _ = it(0f, 5_000f) }
        compose.waitForIdle()
    }

    private fun take(name: String) = captureScreenRoboImage("${System.getProperty("tether.shots")}/gamepad-home$name.png")

    @Test
    fun both_stand_side_by_side_and_are_as_high() {
        val opened = mutableListOf<String>()
        compose.setContent {
            TetherTheme(dark = true) { Home(both, actions = HomeActions(apps = { opened += "apps" }, gamepad = { opened += "pad" })) }
        }
        toEnd()
        val (a, p) = apps().getUnclippedBoundsInRoot() to pad().getUnclippedBoundsInRoot()
        assertEquals(a.top, p.top)
        assertEquals(a.bottom, p.bottom)
        assertEquals((a.right - a.left).value, (p.right - p.left).value, 0.6f)
        assertEquals(10f, (p.left - a.right).value, 0.6f)
        assertTrue(a.bottom - a.top >= 60.dp)
        take("")
        apps().performClick()
        pad().performClick()
        assertEquals(listOf("apps", "pad"), opened)
    }

    @Test
    @Config(qualifiers = "w360dp-h740dp-xhdpi")
    fun on_a_narrow_phone_with_larger_text() {
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, 1.3f)) {
                TetherTheme(dark = false) { Home(both) }
            }
        }
        toEnd()
        assertEquals(apps().getUnclippedBoundsInRoot().bottom, pad().getUnclippedBoundsInRoot().bottom)
        take("-360")
    }

    @Test
    @Config(qualifiers = "w360dp-h740dp-xhdpi")
    fun with_very_large_text_one_stands_below_the_other() {
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, 2f)) {
                TetherTheme(dark = true) { CompositionLocalProvider(LocalColors provides BlackColors) { Home(both) } }
            }
        }
        toEnd()
        assertTrue(pad().getUnclippedBoundsInRoot().top > apps().getUnclippedBoundsInRoot().bottom)
        take("-text")
    }

    @Test
    fun without_it_the_apps_keep_the_whole_row() {
        compose.setContent { TetherTheme(dark = true) { Home(both.copy(gamepad = false)) } }
        toEnd()
        pad().assertDoesNotExist()
        assertTrue(apps().getUnclippedBoundsInRoot().let { it.right - it.left } > 360.dp)
    }

    @Test
    fun alone_it_has_the_whole_row_and_waits_for_the_pc() {
        compose.setContent { TetherTheme(dark = true) { Home(null, both.copy(apps = false)) } }
        toEnd()
        apps().assertDoesNotExist()
        pad().assertIsNotEnabled()
        assertTrue(pad().getUnclippedBoundsInRoot().let { it.right - it.left } > 360.dp)
    }

    /** What the PC says, without one. */
    private fun says(state: PcState?) =
        says(if (state == null) LinkUi(Phase.Off, "My-PC", null, both) else LinkUi(Phase.Online, "My-PC", state, state))

    @Suppress("UNCHECKED_CAST")
    private fun says(link: LinkUi) {
        val app = RuntimeEnvironment.getApplication() as TetherApp
        val ui = PcRepository::class.java.getDeclaredField("_ui").apply { isAccessible = true }
            .get(app.repository) as MutableStateFlow<LinkUi>
        ui.value = link
        compose.waitForIdle()
    }

    private fun seen(text: String) = compose.waitUntil(text, 5_000) {
        shadowOf(Looper.getMainLooper()).idle()
        compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()
    }

    /** Whichever hears first that the phone was removed on the PC, the link or the gamepad: Home says it. */
    @Test
    fun removed_on_the_pc_the_phone_goes_home_and_says_so() {
        val app = RuntimeEnvironment.getApplication() as TetherApp
        app.store.savePaired("""{"pc":"ab","name":"My-PC"}""")
        compose.setContent { TetherTheme(dark = true) { AppRoot(app, FakeClipboard(status = SyncStatus.Off), FakeCheck(false)) } }
        compose.waitForIdle()
        says(both)
        toEnd()
        pad().performClick()
        seen("The gamepad did not start on My-PC. Try again.")
        says(LinkUi(Phase.Forgotten, "My-PC", null, both))
        seen("This PC no longer knows this phone")
        compose.onNodeWithText("Try again").assertDoesNotExist()
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED, compose.activity.requestedOrientation)

        // The gamepad knows it, and the link does not yet.
        app.store.forgotten = true
        says(both)
        toEnd()
        pad().performClick()
        compose.waitUntil(5_000) {
            shadowOf(Looper.getMainLooper()).idle()
            compose.onAllNodesWithText("Power").fetchSemanticsNodes().isNotEmpty()
        }
        compose.onNodeWithText("Try again").assertDoesNotExist()
    }

    @Test
    fun it_opens_the_page_which_gives_everything_back_when_it_is_left() {
        val app = RuntimeEnvironment.getApplication() as TetherApp
        app.store.savePaired("""{"pc":"ab","name":"My-PC"}""")
        val restoration = StateRestorationTester(compose)
        restoration.setContent { TetherTheme(dark = true) { AppRoot(app, FakeClipboard(status = SyncStatus.Off), FakeCheck(false)) } }
        compose.waitForIdle()
        says(both)
        toEnd()
        pad().performClick()
        // This phone has no keys of its own to connect with: as good as any other refusal.
        val failed = "The gamepad did not start on My-PC. Try again."
        seen(failed)
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE, compose.activity.requestedOrientation)
        says(both.copy(gamepad = false))
        seen("Tether on My-PC runs as administrator. Start it normally, then try again.")
        says(both)
        seen(failed)
        // Android ended the app meanwhile: the page is there again, and leaves as ever.
        restoration.emulateSavedInstanceStateRestore()
        says(both)
        seen(failed)
        compose.onNodeWithText("Leave").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Power").assertExists()
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED, compose.activity.requestedOrientation)
        toEnd()
        pad().performClick()
        seen(failed)
        compose.onNodeWithText("Leave").performClick()
        compose.waitForIdle()
        // Where the person was, and not back at the top.
        pad().assertIsDisplayed()

        pad().performClick()
        seen(failed)
        compose.runOnUiThread { app.removePc() }
        compose.waitForIdle()
        compose.waitUntil(5_000) { compose.onAllNodesWithText(failed).fetchSemanticsNodes().isEmpty() }
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED, compose.activity.requestedOrientation)
    }
}
