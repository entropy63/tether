package app.tether.phone.trial

import android.Manifest
import android.os.Looper
import app.tether.phone.camera.Lens
import app.tether.phone.camera.LensKind
import app.tether.phone.camera.Rate
import app.tether.phone.camera.VideoSize
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import java.io.File

@RunWith(RobolectricTestRunner::class)
class PhotoTrialTest {
    @Test
    fun it_ends_by_itself_without_a_camera() {
        val app = RuntimeEnvironment.getApplication()
        shadowOf(app).grantPermissions(Manifest.permission.CAMERA)
        Robolectric.buildActivity(PhotoTrial::class.java).setup()
        val table = File(app.getExternalFilesDir(null), "photos/table.txt")
        val end = System.currentTimeMillis() + 20_000
        while (!table.exists() || !table.readText().trim().endsWith("done")) {
            shadowOf(Looper.getMainLooper()).idle()
            check(System.currentTimeMillis() < end) { if (table.exists()) table.readText() else "no table" }
            Thread.sleep(20)
        }
        assertTrue(table.readText(), "no camera" in table.readText())
    }

    @Test
    fun only_what_the_lens_can_do() {
        val lens = Lens("0", false, LensKind.Main, 1f, VideoSize.STEPS, "0", most = 800, moves = true, rates = listOf(Rate(60, 1080)))
        assertEquals(
            listOf("1080-30", "1080-60", "4K-30", "1080-30-zoom2", "1080-30-moved", "1080-60-moved"), casesOf(lens).map { it.name },
        )
        assertEquals(listOf("1080-30"), casesOf(Lens("2", false, LensKind.Wide, 0.6f, VideoSize.STEPS.take(4), "2")).map { it.name })
    }
}
