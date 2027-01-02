package app.tether.phone

import androidx.compose.ui.unit.dp
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.assertWidthIsAtLeast
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import app.tether.phone.clip.ClipAccess
import app.tether.phone.clip.ClipKind
import app.tether.phone.clip.ClipPage
import app.tether.phone.clip.ClipTab
import app.tether.phone.clip.Opening
import app.tether.phone.clip.SyncStatus
import app.tether.phone.clip.Transfer
import app.tether.phone.ui.clip.BUSY_MS
import app.tether.phone.ui.clip.CheckResult
import app.tether.phone.ui.clip.ClipboardTab
import app.tether.phone.ui.clip.HistoryLock
import app.tether.phone.ui.clip.SHOWN_FOR_MS
import app.tether.phone.ui.clip.SetupActions
import app.tether.phone.ui.theme.TetherTheme
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.Assert.assertNull
import org.robolectric.shadows.ShadowToast
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** What a tap on the real clipboard screen asks for, with a stand-in clipboard. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class ClipScreenTest {
    @get:Rule val compose = createComposeRule()

    private val clipboard = FakeClipboard()
    private val check = FakeCheck()
    private val lock = HistoryLock()
    private var syncTurnedOn = 0
    private var logAsked = 0
    private var lockWanted by mutableStateOf(false)
    private var dots by mutableStateOf(true)

    private fun show(fake: FakeClipboard = clipboard, locked: Boolean = false) {
        lockWanted = locked
        compose.setContent {
            TetherTheme(dark = true) {
                ClipboardTab(
                    fake, lock, check, lockWanted, dots,
                    turnSyncOn = { syncTurnedOn++ },
                    setup = SetupActions(logAgain = { logAsked++ }),
                    now = { CLIP_NOW },
                    decodeOn = Dispatchers.Unconfined,
                )
            }
        }
        compose.waitForIdle()
    }

    private fun click(text: String) {
        compose.onNodeWithText(text).performClick()
        compose.waitForIdle()
    }

    private fun hold(id: String) {
        compose.onNodeWithTag("row $id").performTouchInput { longClick() }
        compose.waitForIdle()
    }

    private fun tap(id: String) {
        compose.onNodeWithTag("row $id").performClick()
        compose.waitForIdle()
    }

    @Test
    fun a_tap_copies_and_leaves_the_confirming_to_android() {
        show()
        tap("link")
        assertEquals(listOf("copy link"), clipboard.calls)
        // Android 13 and newer show their own "copied"; a second one would be one too many.
        compose.onNodeWithText("Copied").assertDoesNotExist()
        assertNull(ShadowToast.getLatestToast())
    }

    @Test
    fun during_a_round_of_sync_the_screen_opens_with_what_was_there() {
        clipboard.round.value = ClipPage(SampleClips.drop(1), SampleClips.size - 1)
        show()
        compose.onNodeWithTag("row password").assertDoesNotExist()
        compose.mainClock.advanceTimeBy(BUSY_MS + 50)
        compose.onNodeWithTag("row password").assertExists()
        compose.onNodeWithTag("row link").assertDoesNotExist()
        clipboard.round.value = null
        compose.waitForIdle()
        compose.onNodeWithTag("row link").assertExists()
    }

    @Test
    @Config(sdk = [32])
    fun where_android_says_nothing_a_toast_says_copied_once() {
        show()
        tap("link")
        compose.onNodeWithText("Copied").assertDoesNotExist()
        assertEquals("Copied", ShadowToast.getTextOfLatestToast())
        assertEquals(1, ShadowToast.shownToastCount())
    }

    @Test
    fun a_copy_that_failed_is_still_said() {
        clipboard.copies = false
        show()
        tap("link")
        compose.onNodeWithText("Could not copy").assertExists()
    }

    @Test
    fun a_tap_on_a_transferred_file_opens_it_and_copies_nothing() {
        show()
        compose.onNodeWithText("in Download/Tether", substring = true).assertExists()
        tap("video")
        assertEquals(listOf("open video"), clipboard.calls)
        compose.onNodeWithText("Copied").assertDoesNotExist()
    }

    @Test
    fun with_no_app_for_it_the_folder_is_shown() {
        clipboard.opening = Opening.NoApp
        show()
        tap("video")
        assertEquals(listOf("open video", "folder video"), clipboard.calls)
        assertEquals("No app here opens it. It is in Download/Tether.", ShadowToast.getTextOfLatestToast())
    }

    @Test
    fun a_file_that_is_gone_is_offered_again() {
        clipboard.opening = Opening.Missing
        show()
        tap("video")
        compose.onNodeWithText("This file was moved or deleted").assertExists()
        click("Cancel")
        assertEquals(listOf("open video"), clipboard.calls)
        tap("video")
        click("Transfer again")
        assertEquals(listOf("open video", "open video", "transfer video"), clipboard.calls)
    }

    @Test
    fun a_file_in_a_folder_that_is_away_is_not_called_deleted() {
        clipboard.set(ClipTab.History, listOf(clip("film", "film.mkv", ClipKind.Video, folder = "SD card/Films")))
        clipboard.opening = Opening.Unreachable
        show()
        tap("film")
        compose.onNodeWithText("This file was moved or deleted").assertDoesNotExist()
        compose.onNodeWithText("This file's folder cannot be reached").assertExists()
        compose.onNodeWithText("It is in SD card/Films. Transfer it from the PC again?").assertExists()
        click("Transfer again")
        assertEquals(listOf("open film", "transfer film"), clipboard.calls)
    }

    @Test
    fun the_messages_name_the_folder_the_file_is_in() {
        clipboard.set(ClipTab.History, listOf(clip("film", "film.mkv", ClipKind.Video, folder = "SD card/Films")))
        clipboard.opening = Opening.NoApp
        show()
        tap("film")
        assertEquals("No app here opens it. It is in SD card/Films.", ShadowToast.getTextOfLatestToast())
    }

    @Test
    fun show_in_folder_is_offered_for_one_transferred_file_only() {
        show()
        hold("link")
        compose.onNodeWithText("Show in folder").assertDoesNotExist()
        tap("link")
        tap("video")
        click("Show in folder")
        assertEquals(listOf("folder video"), clipboard.calls)
    }

    @Test
    fun a_received_file_has_a_folder_button_and_nothing_else_does() {
        clipboard.set(
            ClipTab.History,
            SampleClips + clip("photo", "IMG_2041.png", ClipKind.Photo, ago = 90, bytes = 2_000_000, files = 1) +
                clip("sent", "notes.pdf", ClipKind.File, ago = 91, fromPhone = true),
        )
        show()
        // The video and the picture file: not the text, the one still on the PC or the one sent from here.
        compose.onAllNodesWithContentDescription("Show in folder").assertCountEquals(2)
        // A picture file is in the folder already: "Save" stays with the copied picture only.
        compose.onAllNodesWithText("Save").assertCountEquals(1)
        compose.onAllNodesWithContentDescription("Show in folder")[0].assertHeightIsAtLeast(48.dp)
            .assertWidthIsAtLeast(48.dp).performClick()
        compose.waitForIdle()
        assertEquals(listOf("folder video"), clipboard.calls)
        // While ticking, the bar below has the same thing: the rows stay quiet.
        hold("link")
        compose.onAllNodesWithContentDescription("Show in folder").assertCountEquals(0)
    }

    @Test
    fun the_folder_button_says_so_when_the_file_is_gone_or_nothing_opens() {
        clipboard.opening = Opening.Missing
        show()
        compose.onNodeWithContentDescription("Show in folder").performClick()
        compose.onNodeWithText("This file was moved or deleted").assertExists()
        click("Cancel")
        clipboard.opening = Opening.Failed
        compose.onNodeWithContentDescription("Show in folder").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("No file manager opened. The file is in Download/Tether.").assertExists()
    }

    @Test
    fun something_still_on_the_pc_is_not_copied() {
        show()
        tap("invoice")
        assertEquals(emptyList<String>(), clipboard.calls)
        compose.onNodeWithText("Still on the PC. Press Transfer first.").assertExists()
    }

    @Test
    fun ticked_texts_are_copied_in_that_order() {
        show()
        hold("meeting")
        tap("link")
        compose.onNodeWithTag("row link").assertIsSelected()
        click("Copy 2 together")
        assertEquals(listOf("copy meeting, link"), clipboard.calls)
        compose.onNodeWithText("Copied 2 texts together").assertDoesNotExist()
        compose.onNodeWithText("Done").assertDoesNotExist()
    }

    @Test
    fun deleting_asks_first() {
        show()
        click("Select")
        tap("link")
        click("Delete")
        click("Cancel")
        assertEquals(emptyList<String>(), clipboard.calls)
        click("Delete")
        compose.onNodeWithTag("confirm").performClick()
        compose.waitForIdle()
        assertEquals(listOf("remove link history"), clipboard.calls)
        compose.onNodeWithTag("row link").assertDoesNotExist()
    }

    @Test
    fun a_text_can_be_kept_in_saved() {
        show()
        hold("link")
        click("Keep in Saved")
        assertEquals(listOf("pin link"), clipboard.calls)
    }

    @Test
    fun a_saved_text_can_be_typed_in() {
        show()
        click("Saved")
        click("Add text")
        compose.onNodeWithTag("Title (optional)").performTextInput("Gate code")
        compose.onNodeWithTag("Text").performTextInput("Ring twice")
        click("Save")
        assertEquals(listOf("add [Gate code] Ring twice"), clipboard.calls)
    }

    @Test
    fun search_narrows_the_list_and_says_when_nothing_matches() {
        show()
        compose.onNodeWithTag("Search").performTextInput("meeting")
        compose.waitForIdle()
        compose.onNodeWithTag("row meeting").assertExists()
        compose.onNodeWithTag("row link").assertDoesNotExist()
        compose.onNodeWithTag("Search").performTextInput("zzz")
        compose.waitForIdle()
        compose.onNodeWithText("No matches").assertExists()
        compose.onNodeWithContentDescription("Clear").performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("row link").assertExists()
    }

    @Test
    fun a_password_is_shown_for_a_few_seconds_after_the_check() {
        show()
        click("Show")
        assertEquals(listOf("Show password"), check.asked)
        compose.onNodeWithText("not-a-real-password").assertDoesNotExist()
        compose.mainClock.autoAdvance = false
        compose.runOnUiThread { check.answer(CheckResult.Passed) }
        compose.mainClock.advanceTimeBy(500)
        compose.onNodeWithText("not-a-real-password").assertExists()
        compose.mainClock.advanceTimeBy(SHOWN_FOR_MS - 1_500)
        compose.onNodeWithText("not-a-real-password").assertExists()
        compose.mainClock.advanceTimeBy(2_000)
        compose.onNodeWithText("not-a-real-password").assertDoesNotExist()
        compose.onNodeWithText("Show").assertExists()
    }

    @Test
    fun a_refused_check_shows_nothing() {
        show()
        click("Show")
        compose.runOnUiThread { check.answer(CheckResult.Cancelled) }
        compose.waitForIdle()
        compose.onNodeWithText("not-a-real-password").assertDoesNotExist()
    }

    @Test
    fun with_dots_off_private_copies_are_plain() {
        dots = false
        show()
        compose.onNodeWithText("not-a-real-password").assertExists()
        compose.onNodeWithText("Show").assertDoesNotExist()
        compose.onNodeWithText("Password").assertExists()
    }

    @Test
    fun a_picture_can_be_saved() {
        show()
        click("Save")
        assertEquals(listOf("save shot"), clipboard.calls)
        compose.onNodeWithText("Saved to Pictures/Tether").assertExists()
    }

    @Test
    fun a_transfer_can_be_started_and_cancelled() {
        show()
        click("Transfer")
        compose.onNodeWithText("Starting").assertExists()
        click("Cancel")
        assertEquals(listOf("transfer invoice", "cancel invoice"), clipboard.calls)
        compose.onNodeWithText("Transfer").assertExists()
    }

    @Test
    fun a_file_that_arrived_but_was_not_moved_can_be_tried_again() {
        val here = FakeClipboard(
            history = listOf(clip("report", "report.pdf", ClipKind.File, bytes = 10)),
            transfers = mapOf("report" to Transfer(0, 0, failed = true)),
        )
        show(here)
        click("Try again")
        assertEquals(listOf("transfer report"), here.calls)
    }

    @Test
    fun there_is_no_transfer_button_while_sync_is_off() {
        val off = FakeClipboard(status = SyncStatus.Off)
        show(off)
        compose.onNodeWithText("Transfer").assertDoesNotExist()
        click("Turn on")
        assertEquals(1, syncTurnedOn)
    }

    @Test
    fun the_locked_tab_shows_nothing_until_the_check_passes() {
        show(locked = true)
        compose.onNodeWithText("Clipboard is locked").assertExists()
        compose.onNodeWithTag("row link").assertDoesNotExist()
        assertEquals(listOf("Open clipboard"), check.asked)
        compose.runOnUiThread { check.answer(CheckResult.Cancelled) }
        compose.waitForIdle()
        assertEquals(1, check.asked.size)
        click("Unlock")
        compose.runOnUiThread { check.answer(CheckResult.Passed) }
        compose.waitForIdle()
        compose.onNodeWithTag("row link").assertExists()
        compose.runOnUiThread { lock.leftForeground() }
        compose.waitForIdle()
        compose.onNodeWithTag("row link").assertDoesNotExist()
        compose.onNodeWithText("Clipboard is locked").assertExists()
    }

    @Test
    fun with_no_screen_lock_it_says_so_and_shows_the_history() {
        check.available = false
        show(locked = true)
        compose.onNodeWithText("This phone has no screen lock, so the history is not locked.").assertExists()
        compose.onNodeWithTag("row link").assertExists()
        // And there is nothing to ask before showing a password.
        click("Show")
        compose.onNodeWithText("not-a-real-password").assertExists()
        assertEquals(emptyList<String>(), check.asked)
    }

    @Test
    fun the_setup_card_opens_and_goes_away() {
        val missing = FakeClipboard(access = ClipAccess(false, false, false, true, true))
        show(missing)
        compose.onNodeWithText("3 things to allow").assertExists()
        compose.onNodeWithText("Appear on top").assertDoesNotExist()
        click("Set up")
        compose.onNodeWithText("Appear on top").assertExists()
        compose.onNodeWithText("Read copies in background").assertExists()
        compose.onNodeWithText("No log access box").assertExists()
        // The one given from the PC has no button.
        compose.onNodeWithText("Allow").assertExists()
        compose.onNodeWithText("Open").assertExists()
        compose.runOnUiThread { missing.access.value = Allowed }
        compose.waitForIdle()
        compose.onNodeWithText("Sync setup").assertDoesNotExist()
    }

    @Test
    fun log_access_can_be_asked_for_again() {
        show(FakeClipboard(access = Allowed.copy(logsFlowing = false)))
        compose.onNodeWithText("Android needs you to allow log access again").assertExists()
        click("Allow")
        assertEquals(1, logAsked)
    }

    @Test
    fun allow_always_says_what_it_came_to() {
        val fake = FakeClipboard(access = Allowed.copy(logsFlowing = false, logChecking = true))
        show(fake)
        compose.onNodeWithText("Checking log access").assertExists()
        // Still a button: pressing it again starts over.
        click("Checking")
        assertEquals(1, logAsked)

        compose.runOnUiThread {
            fake.access.value = Allowed.copy(logsFlowing = false, logRefused = true)
        }
        compose.waitForIdle()
        compose.onNodeWithText("Log access is not working").assertExists()
        compose.onNodeWithText("said no without asking", substring = true).assertExists()
        click("Try again")
        assertEquals(2, logAsked)

        compose.runOnUiThread {
            fake.access.value = Allowed.copy(logsFlowing = false, logRefused = true, logTooSoon = true)
        }
        compose.waitForIdle()
        compose.onNodeWithText("Wait a minute", substring = true).assertExists()
    }

    @Test
    fun a_missing_notification_permission_is_not_folded_away() {
        show(FakeClipboard(access = Allowed.copy(notifications = false)))
        compose.onNodeWithText("Allow notifications").assertExists()
        compose.onNodeWithText("Sync setup").assertDoesNotExist()
    }

    @Test
    fun more_rows_are_asked_for_as_the_list_is_scrolled() {
        val many = (1..130).map { clip("n$it", "Line $it", ago = it.toLong()) }
        show(FakeClipboard(history = many))
        compose.onNodeWithText("Line 120").assertDoesNotExist()
        listOf(49, 99, 129).forEach {
            compose.onNode(hasScrollToNodeAction()).performScrollToIndex(it)
            compose.waitForIdle()
        }
        compose.onNodeWithText("Line 130").assertExists()
    }

    @Test
    fun a_change_reloads_the_list() {
        show()
        compose.runOnUiThread { clipboard.set(ClipTab.History, listOf(clip("new", "Just arrived", ago = 0))) }
        compose.waitForIdle()
        compose.onNodeWithText("Just arrived").assertExists()
        compose.onNodeWithTag("row link").assertDoesNotExist()
    }
}
