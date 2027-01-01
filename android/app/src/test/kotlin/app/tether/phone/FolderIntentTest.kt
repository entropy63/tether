package app.tether.phone

import android.app.DownloadManager
import android.content.Intent
import app.tether.phone.clip.SAMSUNG_FILES
import app.tether.phone.clip.folderIntents
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class FolderIntentTest {
    @Test
    fun my_files_first_then_the_files_app_then_downloads() {
        val asked = folderIntents(root = "/storage/emulated/0")
        assertEquals(3, asked.size)
        assertEquals("samsung.myfiles.intent.action.LAUNCH_MY_FILES", asked[0].action)
        assertEquals(SAMSUNG_FILES, asked[0].`package`)
        assertEquals(
            "/storage/emulated/0/Download/Tether",
            asked[0].getStringExtra("samsung.myfiles.intent.extra.START_PATH"),
        )
        assertEquals(Intent.ACTION_VIEW, asked[1].action)
        assertEquals("primary:Download/Tether", asked[1].data?.lastPathSegment)
        assertEquals(DownloadManager.ACTION_VIEW_DOWNLOADS, asked[2].action)
        assertTrue(asked.all { it.flags and Intent.FLAG_ACTIVITY_NEW_TASK != 0 })
    }
}
