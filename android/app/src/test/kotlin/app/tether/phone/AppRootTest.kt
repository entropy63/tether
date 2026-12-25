package app.tether.phone

import androidx.activity.ComponentActivity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import app.tether.phone.clip.SyncStatus
import app.tether.phone.ui.AppRoot
import app.tether.phone.ui.clip.CheckResult
import app.tether.phone.ui.theme.TetherTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/** The app as it is put together: the bottom bar, the tabs and the sync switch. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class AppRootTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private val clipboard = FakeClipboard(status = SyncStatus.Off)
    private val check = FakeCheck(available = false)

    @Before
    fun paired() {
        app.store.savePaired("""{"pc":"ab","name":"Ali-PC"}""")
        compose.setContent { TetherTheme(dark = true) { AppRoot(app, clipboard, check) } }
        compose.waitForIdle()
    }

    private fun click(text: String) {
        compose.onNodeWithText(text).performClick()
        compose.waitForIdle()
    }

    private fun back() {
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
    }

    @Test
    fun home_and_clipboard_are_tabs_and_back_goes_home() {
        compose.onNodeWithText("Power").assertExists()
        click("Clipboard")
        compose.onNodeWithTag("row link").assertExists()
        // Back first ends ticking, then leaves the tab.
        click("Select")
        back()
        compose.onNodeWithText("Done").assertDoesNotExist()
        compose.onNodeWithTag("row link").assertExists()
        back()
        compose.onNodeWithText("Power").assertExists()
    }

    @Test
    fun keys_and_stats_are_tabs_too_and_back_goes_home() {
        click("Keys & mouse")
        compose.onNodeWithText("Show keyboard").assertExists()
        back()
        compose.onNodeWithText("Power").assertExists()
        click("Stats")
        compose.onNodeWithText("Read again").assertExists()
        back()
        compose.onNodeWithText("Power").assertExists()
    }

    @Test
    fun removing_the_pc_asks_for_the_screen_lock_first() {
        check.available = true
        compose.onNodeWithContentDescription("Settings").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Remove this PC").performScrollTo()
        // That stops where the row is just inside the list, which runs on under the bottom bar.
        compose.onNode(hasScrollAction()).performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, 400f) }
        compose.waitForIdle()
        click("Remove this PC")
        click("Remove")
        assertEquals(listOf("Remove this PC"), check.asked)
        compose.runOnUiThread { check.answer(CheckResult.Cancelled) }
        compose.waitForIdle()
        assertNotNull(app.store.record())
    }

    @Test
    fun the_sync_switch_tells_the_clipboard() {
        click("Clipboard")
        click("Turn on")
        assertEquals(listOf("sync true"), clipboard.calls)
        click("Home")
        compose.onNodeWithContentDescription("Settings").performClick()
        compose.waitForIdle()
        click("Sync with PC")
        assertEquals(listOf("sync true", "sync false"), clipboard.calls)
        assertFalse(app.settings.prefs.value.sync)
        // Settings is not a tab, but the bar still leads away from it.
        click("Clipboard")
        compose.onNodeWithTag("row link").assertExists()
    }
}
