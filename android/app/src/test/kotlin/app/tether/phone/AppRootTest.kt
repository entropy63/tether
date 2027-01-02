package app.tether.phone

import android.os.Looper
import androidx.activity.ComponentActivity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import app.tether.phone.clip.KeptClips
import app.tether.phone.clip.SyncStatus
import app.tether.phone.data.Settings
import app.tether.phone.apps.AppShelf
import app.tether.phone.data.pcIdOfFingerprint
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcApps
import app.tether.phone.link.PcRepository
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.ui.AppRoot
import app.tether.phone.ui.StopWords
import app.tether.phone.ui.clip.CheckResult
import app.tether.phone.ui.home.HomeBox
import app.tether.phone.ui.home.HomeLayouts
import app.tether.phone.ui.home.Sight
import app.tether.phone.ui.theme.TetherTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowToast
import java.io.File
import kotlinx.coroutines.flow.MutableStateFlow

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
        app.pairedWith()
        compose.setContent { TetherTheme(dark = true) { AppRoot(app, clipboard, check) } }
        compose.waitForIdle()
    }

    /** What the PC says, without one. */
    @Suppress("UNCHECKED_CAST")
    private fun says(state: PcState) {
        val ui = PcRepository::class.java.getDeclaredField("_ui").apply { isAccessible = true }
            .get(app.repository) as MutableStateFlow<LinkUi>
        ui.value = LinkUi(Phase.Online, "My-PC", state, state)
        compose.waitForIdle()
    }

    private fun kept() = File(app.noBackupFilesDir, "apps").walk().count { it.isFile }

    /** Files are read and written beside the main thread. */
    private fun until(what: String, met: () -> Boolean) = compose.waitUntil(what, 10_000) {
        shadowOf(Looper.getMainLooper()).idle()
        met()
    }

    @Test
    fun the_clipboard_from_before_the_update_can_be_put_back_while_it_is_kept() {
        compose.onNodeWithText("Settings").performClick()
        compose.waitForIdle()
        compose.onAllNodesWithText("Clipboard before the update").assertCountEquals(0)
        clipboard.kept = KeptClips(before = CLIP_NOW)
        clipboard.revision.value++
        until("the row") { compose.onAllNodesWithText("Clipboard before the update").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("Put back").performScrollTo().performClick()
        compose.waitForIdle()
        assertFalse("it asks first", "goBack" in clipboard.calls)
        compose.onNodeWithText("Cancel").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Put back").performScrollTo().performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("confirm").performClick()
        compose.waitForIdle()
        assertEquals(1, clipboard.calls.count { it == "goBack" })
        assertNull(ShadowToast.getLatestToast())
    }

    @Test
    fun what_was_there_when_the_old_clipboard_was_put_back_has_a_row_too() {
        clipboard.kept = KeptClips(after = CLIP_NOW)
        compose.onNodeWithText("Settings").performClick()
        val row = compose.onAllNodesWithText("Clipboard from after the update")
        until("the row") { row.fetchSemanticsNodes().isNotEmpty() }
        compose.onAllNodesWithText("Put back").assertCountEquals(0)
        compose.onNodeWithText("Delete now").performScrollTo().performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Delete the clipboard from after the update?").assertIsDisplayed()
        assertFalse("it asks first", "deleteAfter" in clipboard.calls)
        compose.onNodeWithTag("confirm").performClick()
        until("no row") { row.fetchSemanticsNodes().isEmpty() }
        assertEquals(1, clipboard.calls.count { it == "deleteAfter" })
        assertFalse("deleteCopy" in clipboard.calls)
    }

    @Test
    fun an_old_clipboard_that_cannot_be_deleted_is_said() {
        clipboard.kept = KeptClips(before = CLIP_NOW)
        clipboard.keptFails = true
        compose.onNodeWithText("Settings").performClick()
        until("the row") { compose.onAllNodesWithText("Clipboard before the update").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("Delete now").performScrollTo().performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("confirm").performClick()
        until("said") { ShadowToast.getTextOfLatestToast() == "Could not delete it. Try again." }
        compose.onNodeWithText("Clipboard before the update").assertExists()
        compose.onNodeWithText("Put back").performScrollTo().performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("confirm").performClick()
        until("said") { ShadowToast.getTextOfLatestToast() == "Could not put it back. Try again." }
    }

    @Test
    fun the_clipboard_from_before_the_update_is_deleted_after_one_question() {
        clipboard.kept = KeptClips(before = CLIP_NOW)
        compose.onNodeWithText("Settings").performClick()
        until("the row") { compose.onAllNodesWithText("Clipboard before the update").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("Delete now").performScrollTo().performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Delete the clipboard from before the update?").assertIsDisplayed()
        compose.onNodeWithText("Cancel").performClick()
        compose.waitForIdle()
        assertFalse("it asks first", "deleteCopy" in clipboard.calls)
        compose.onNodeWithText("Delete now").performScrollTo().performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("confirm").performClick()
        until("no row") { compose.onAllNodesWithText("Clipboard before the update").fetchSemanticsNodes().isEmpty() }
        assertEquals(1, clipboard.calls.count { it == "deleteCopy" })
        assertFalse("goBack" in clipboard.calls)
    }

    @Test
    fun the_apps_are_a_page_of_home_and_go_with_the_pc() {
        val shelf = AppShelf(File(app.noBackupFilesDir, "apps"), File(app.cacheDir, "apps"), paired = app.pcs::ids)
        val pc = pcIdOfFingerprint("ab")
        shelf.saveList(pc, PcApps(1, SampleApps))
        shelf.savePins(pc, listOf(sample("Music").id))
        says(SampleState.copy(apps = true))
        fun row() = compose.onNodeWithTag("open an app")
        // To the end: only there is it clear of the bar.
        compose.onNode(hasScrollAction()).performSemanticsAction(SemanticsActions.ScrollBy) { val _ = it(0f, 5_000f) }
        compose.waitForIdle()
        row().performClick()
        compose.waitForIdle()
        // The list the phone kept, at once.
        until("the list") { compose.onAllNodesWithText("Pinned").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("Home").assertIsSelected()
        back()
        // Where the person was, and not back at the top.
        row().assertIsDisplayed()
        row().performClick()
        // Back empties the search first, and only then leaves.
        compose.onNodeWithTag("search").performTextInput("music")
        compose.waitForIdle()
        back()
        compose.onNodeWithTag("search").assertExists()
        until("the list again") { compose.onAllNodesWithText("All apps").fetchSemanticsNodes().isNotEmpty() }
        // The right was taken away on the PC.
        says(SampleState)
        compose.onNodeWithTag("search").assertDoesNotExist()
        compose.onNodeWithText("Power").assertExists()
        row().assertDoesNotExist()

        assertEquals(2, kept())
        compose.runOnUiThread { app.removePc() }
        until("forgotten") { kept() == 0 }
    }

    private fun click(text: String) {
        compose.onNodeWithText(text).performClick()
        compose.waitForIdle()
    }

    /** The one in the bar: Settings has a group of that name. */
    private fun home() {
        compose.onNode(hasText("Home") and isSelectable()).performClick()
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
        click("Keys")
        compose.onNodeWithText("Show keyboard").assertExists()
        back()
        compose.onNodeWithText("Power").assertExists()
        click("Stats")
        compose.onNodeWithText("The last minute. Live only while this screen is open.").assertExists()
        back()
        compose.onNodeWithText("Power").assertExists()
    }

    @Test
    fun home_is_edited_from_settings_and_from_a_box_and_kept() {
        says(SampleState)
        click("Settings")
        click("Edit Home")
        // The bar gives its room, as for the rows of Keys.
        compose.onNodeWithTag("bottom bar").assertDoesNotExist()
        compose.onNodeWithContentDescription("Remove Projection").performClick()
        compose.waitForIdle()
        click("Done")
        compose.onNodeWithTag("bottom bar").assertExists()
        compose.onNodeWithText("Projection").assertDoesNotExist()
        assertFalse(HomeBox.Projection in Settings(app).prefs.value.home.one.seen(0, Sight()))

        compose.onNodeWithText("Power").performTouchInput { longClick() }
        compose.waitForIdle()
        compose.onNodeWithTag("put back projection").performClick()
        compose.waitForIdle()
        back()
        compose.onNodeWithText("Projection").assertExists()
        compose.onNodeWithText("Edit Home").assertDoesNotExist()
        assertEquals(HomeLayouts(), app.settings.prefs.value.home)
        // The PC is removed meanwhile: paired again, Home is as ever.
        compose.onNodeWithText("Power").performTouchInput { longClick() }
        compose.waitForIdle()
        compose.runOnUiThread { app.removePc() }
        compose.waitForIdle()
        compose.onNodeWithText("Edit Home").assertDoesNotExist()
        compose.runOnUiThread { app.pairsWith("ab") }
        until("paired") { app.pcs.current.value != null }
        compose.waitForIdle()
        says(SampleState)
        compose.onNodeWithTag("bottom bar").assertExists()
    }

    @Test
    fun the_music_box_in_settings_is_the_size_of_the_sound_box() {
        says(SampleState)
        fun width() = compose.onNodeWithContentDescription("Volume").getUnclippedBoundsInRoot().let { it.right - it.left }
        val small = width()
        click("Settings")
        compose.onNodeWithText("Small").assertIsSelected()
        click("Wide")
        compose.onNodeWithText("Wide").assertIsSelected()
        home()
        assertTrue(width() > small * 1.5f)
        click("Settings")
        click("Edit Home")
        compose.onNodeWithContentDescription("Make Sound small").performClick()
        compose.waitForIdle()
        click("Done")
        assertEquals(small, width())
    }

    @Test
    fun removing_the_pc_asks_for_the_screen_lock_first() {
        check.available = true
        click("Settings")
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

    /** Tailscale is not on here, so no laptop is reached. */
    @Test
    fun wake_through_another_computer_from_settings_to_the_button() {
        app.store.saveRecord("""{"pc":"ab","name":"My-PC","addresses":["192.168.77.10"]}""")
        fun says(part: String) = until(part) {
            compose.onAllNodesWithText(part, substring = true).fetchSemanticsNodes().isNotEmpty()
        }
        click("Wake")
        says("Settings can add another computer for it.")
        click("Settings")
        compose.onNodeWithTag("Address Tether Wake shows").performScrollTo().performTextInput("http://100.101.102.103:47830/")
        compose.waitForIdle()
        // The first belongs to the away address.
        compose.onAllNodesWithText("Save")[1].performScrollTo().performSemanticsAction(SemanticsActions.OnClick)
        says("Saved, but not reached.")
        assertEquals("100.101.102.103", app.store.wakeHelper())
        home()
        click("Wake")
        says("Your other computer can't be reached. Is Tailscale on?")
        click("Settings")
        compose.onNodeWithText("100.101.102.103").assertExists()
        compose.onNodeWithText("Saved, but not reached.", substring = true).assertDoesNotExist()
    }

    @Test
    fun a_code_for_another_device_comes_only_after_the_screen_lock() {
        check.available = true
        // The screen lock is looked at when the app comes back.
        compose.activityRule.scenario.moveToState(androidx.lifecycle.Lifecycle.State.STARTED)
        compose.activityRule.scenario.moveToState(androidx.lifecycle.Lifecycle.State.RESUMED)
        // An older PC cannot do it.
        says(SampleState)
        click("Settings")
        compose.onNodeWithTag("add device").assertDoesNotExist()
        says(SampleState.copy(invite = true))
        fun press() {
            compose.onNodeWithTag("add device").performScrollTo()
            compose.onNodeWithTag("add device").performSemanticsAction(SemanticsActions.OnClick)
            compose.waitForIdle()
        }
        press()
        assertEquals(listOf("Add a phone or tablet"), check.asked)
        compose.onNodeWithTag("add device").assertExists()
        compose.runOnUiThread { check.answer(CheckResult.Cancelled) }
        compose.waitForIdle()
        compose.onNodeWithTag("add device").assertExists()
        press()
        compose.runOnUiThread { check.answer(CheckResult.Passed) }
        compose.waitForIdle()
        // The page: there is no PC here, and it says so. It covers the bar.
        compose.onNodeWithTag("add device").assertDoesNotExist()
        compose.onNodeWithText("Clipboard").assertDoesNotExist()
        until("no code") { compose.onAllNodesWithText("Not added").fetchSemanticsNodes().isNotEmpty() }
        back()
        compose.onNodeWithTag("add device").assertExists()
        // Each code asks again.
        press()
        assertEquals(3, check.asked.size)
    }

    @Test
    fun the_sync_switch_tells_the_clipboard() {
        click("Clipboard")
        click("Turn on")
        assertEquals(listOf("sync true"), clipboard.calls)
        home()
        click("Settings")
        compose.waitForIdle()
        click("Sync with PC")
        assertEquals(listOf("sync true", "sync false"), clipboard.calls)
        assertFalse(app.settings.prefs.value.sync)
        // Settings is not a tab, but the bar still leads away from it.
        click("Clipboard")
        compose.onNodeWithTag("row link").assertExists()
    }

    /** Pressed by what it does: the bar may lie over where it is. */
    private fun press(text: String) {
        compose.onNodeWithText(text).performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
    }

    @Test
    fun tether_is_stopped_in_the_background_only_after_a_yes_and_home_has_the_way_back() {
        compose.onNodeWithText(StopWords.NOW).assertDoesNotExist()
        click("Settings")
        press(StopWords.STOP)
        for (what in listOf("Find my phone", "clipboard sync", "files from the PC", "pausing this phone's sound")) {
            compose.onNodeWithText(what, substring = true).assertExists()
        }
        click("Cancel")
        assertFalse(app.settings.prefs.value.stopped)
        assertTrue(clipboard.calls.isEmpty())

        press(StopWords.STOP)
        click("Stop")
        assertTrue(app.settings.prefs.value.stopped)
        assertEquals(listOf("sync false"), clipboard.calls)
        compose.onNodeWithText(StopWords.NOW).assertExists()
        compose.onNodeWithText(StopWords.STOP).assertDoesNotExist()
        // The switch says what comes back.
        compose.onNodeWithText("Sync with PC").assertIsOn()

        home()
        compose.onNodeWithText(StopWords.NOW).assertIsDisplayed()
        // The app itself goes on.
        compose.onNodeWithText("Power").assertExists()
        click(StopWords.ON)
        compose.onNodeWithText(StopWords.NOW).assertDoesNotExist()
        assertFalse(app.settings.prefs.value.stopped)
        assertEquals(listOf("sync false", "sync true"), clipboard.calls)
    }

    @Test
    fun stopping_names_the_camera_while_its_switch_is_on_and_its_row_waits() {
        app.settings.setCamera(true)
        says(SampleState.copy(camera = true))
        click("Settings")
        press(StopWords.STOP)
        compose.onNodeWithText("the PC camera", substring = true).assertExists()
        click("Stop")
        assertFalse(app.settings.prefs.value.camera)
        compose.onNodeWithText("Use as the PC's camera").assertIsOn()
        compose.onNodeWithText("Apps on your PC can turn on", substring = true).assertDoesNotExist()
        press(StopWords.ON)
        assertTrue(app.settings.prefs.value.camera)
        compose.onNodeWithText("Apps on your PC can turn on", substring = true).assertExists()
        app.settings.setCamera(false)
        press(StopWords.STOP)
        compose.onNodeWithText("the PC camera", substring = true).assertDoesNotExist()
    }

    @Test
    fun settings_have_sync_then_stop_and_further_down_the_downloads() {
        says(SampleState.copy(downloads = true))
        click("Settings")
        fun top(text: String) = compose.onNodeWithText(text).fetchSemanticsNode().positionInRoot.y
        val order = listOf("Sync with PC", StopWords.STOP, "Let the PC control this phone's sound", "Tell me when a download finishes")
        assertEquals(order, order.sortedBy(::top))
        compose.onNodeWithText("A notice on this phone. It names no file.").assertExists()
        press(StopWords.STOP)
        compose.onNodeWithText("the notice of a finished download", substring = true).assertExists()
        click("Stop")
        assertEquals(order[0], order.minus(StopWords.STOP).minBy(::top))
        // The switch stays as it is and says what it waits for.
        compose.onNodeWithText("Tell me when a download finishes").assertIsOn()
        compose.onNodeWithText("A notice on this phone. It names no file.").assertDoesNotExist()
        assertTrue(app.settings.prefs.value.tellDownloads)
        // A PC without downloads: as before.
        says(SampleState.copy(downloads = null))
        compose.onNodeWithText("Tell me when a download finishes").assertDoesNotExist()
        press(StopWords.ON)
        press(StopWords.STOP)
        compose.onNodeWithText("the notice of a finished download", substring = true).assertDoesNotExist()
    }

    @Test
    fun turned_on_again_from_the_clipboard_sync_that_was_off_is_still_off() {
        app.settings.setSync(false)
        app.settings.setStopped(true)
        click("Clipboard")
        compose.onNodeWithText("Sync is off. Copies stay on this phone.").assertDoesNotExist()
        click(StopWords.ON)
        assertEquals(listOf("sync false"), clipboard.calls)
        compose.onNodeWithText("Sync is off. Copies stay on this phone.").assertExists()
        click("Turn on")
        assertEquals(listOf("sync false", "sync true"), clipboard.calls)
    }
}
