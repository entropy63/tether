package app.tether.phone

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import app.tether.phone.clip.Clipboard
import app.tether.phone.clip.SaveIn
import app.tether.phone.ui.settings.SaveFolderTile
import app.tether.phone.ui.settings.rememberSaveFolder
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.TetherTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** "Save files from your PC in" in Settings, its sheet and Android's chooser. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class SaveFolderTileTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val music = SaveIn.Folder("content://com.android.externalstorage.documents/tree/primary%3AMusic", "Music")
    private var where: SaveIn by mutableStateOf(SaveIn.Tether)
    private var shown by mutableStateOf(true)
    private var there = true
    private var looked = 0
    private var given: Uri? = null
    private var takes = true

    private val clipboard = object : Clipboard by FakeClipboard() {
        override suspend fun saveIn(where: SaveIn) {
            this@SaveFolderTileTest.where = where
        }

        override suspend fun saveIn(tree: Uri): Boolean {
            given = tree
            if (takes) where = music
            return takes
        }

        override suspend fun folderReachable(): Boolean {
            looked++
            return there
        }
    }

    private fun show() = compose.setContent {
        TetherTheme(DarkColors) {
            val settings = rememberSaveFolder(clipboard, where, shown)
            if (shown) SaveFolderTile(settings.ui, settings.actions)
        }
    }

    private fun choice(name: String) = compose.onNode(hasText(name) and isSelectable())

    private fun open() = compose.onNodeWithText("Save files from your PC in").assertHeightIsAtLeast(48.dp).performClick()

    private fun answer(uri: Uri?) {
        val asked = shadowOf(compose.activity).nextStartedActivityForResult
        assertEquals(Intent.ACTION_OPEN_DOCUMENT_TREE, asked.intent.action)
        assertTrue(asked.intent.getBooleanExtra(Intent.EXTRA_LOCAL_ONLY, false))
        compose.runOnUiThread {
            shadowOf(compose.activity).receiveResult(
                asked.intent, if (uri == null) Activity.RESULT_CANCELED else Activity.RESULT_OK, uri?.let { Intent().setData(it) },
            )
        }
        compose.waitForIdle()
    }

    @Test
    fun it_says_the_folder_and_a_tap_offers_the_three() {
        show()
        compose.onNodeWithText("Download/Tether").assertExists()
        open()
        choice("Download/Tether").assertIsSelected().assertHeightIsAtLeast(48.dp)
        choice("Another folder…").assertIsNotSelected()
        choice("Download").assertIsNotSelected().performClick()
        compose.waitForIdle()
        assertEquals(SaveIn.Download, where)
        compose.onNodeWithText("Another folder…").assertDoesNotExist()
        compose.onNodeWithText("Download").assertExists()
    }

    @Test
    fun another_folder_comes_from_androids_chooser() {
        show()
        open()
        choice("Another folder…").performClick()
        compose.waitForIdle()
        answer(Uri.parse(music.tree))
        assertEquals(Uri.parse(music.tree), given)
        compose.onNodeWithText("Music").assertExists()
        // The next time it starts where it is now.
        open()
        choice("Another folder…").assertIsSelected().performClick()
        compose.waitForIdle()
        @Suppress("DEPRECATION")
        val start = shadowOf(compose.activity).peekNextStartedActivityForResult().intent
            .getParcelableExtra<Uri>(DocumentsContract.EXTRA_INITIAL_URI)
        assertEquals(Uri.parse(music.tree), start)
    }

    @Test
    fun leaving_the_chooser_changes_nothing() {
        show()
        open()
        choice("Another folder…").performClick()
        compose.waitForIdle()
        answer(null)
        assertNull(given)
        assertEquals(SaveIn.Tether, where)
        compose.onNodeWithText("Choose again").assertDoesNotExist()
    }

    @Test
    fun a_folder_that_takes_nothing_is_said() {
        takes = false
        show()
        open()
        choice("Another folder…").performClick()
        compose.waitForIdle()
        answer(Uri.parse(music.tree))
        compose.onNodeWithText("Tether cannot save in that folder. Choose another one.").assertExists()
        compose.onNodeWithText("Download/Tether").assertExists()
    }

    @Test
    fun a_folder_that_cannot_be_reached_is_said_and_can_be_chosen_again() {
        where = music
        there = false
        show()
        compose.waitForIdle()
        compose.onNodeWithText("This folder cannot be reached. Until it can, files go to Download/Tether.").assertExists()
        there = true
        compose.onNodeWithText("Choose again").assertHeightIsAtLeast(48.dp).performClick()
        compose.waitForIdle()
        answer(Uri.parse(music.tree))
        compose.onNodeWithText("Choose again").assertDoesNotExist()
    }

    @Test
    fun the_folder_is_looked_at_only_while_the_page_is_shown() {
        shown = false
        show()
        compose.waitForIdle()
        assertEquals(0, looked)
        shown = true
        compose.waitForIdle()
        assertEquals(1, looked)
    }
}
