package app.tether.phone

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.hardware.camera2.CaptureResult
import android.media.ExifInterface
import app.tether.phone.camera.PhotoWay
import app.tether.phone.camera.Shot
import app.tether.phone.camera.VideoSize
import app.tether.phone.camera.finished
import app.tether.phone.camera.isSettled
import app.tether.phone.camera.photoSize
import app.tether.phone.camera.photoWays
import app.tether.phone.camera.smallSize
import app.tether.phone.link.CameraView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream

@RunWith(RobolectricTestRunner::class)
class PhotoTest {
    private val hd = VideoSize(1920, 1080)
    private val both = listOf(PhotoWay.Beside, PhotoWay.Alone)
    private val alone = listOf(PhotoWay.Alone)

    @Test
    fun only_what_android_promises_is_not_asked_for() {
        fun ways(drawn: VideoSize = hd, fps: Int = 30, cutting: Boolean = false, behind: Boolean = false, works: Boolean? = null) =
            photoWays(drawn, fps, cutting, behind) { works ?: error("asked") }
        assertEquals(both, ways())
        assertEquals(both, ways(VideoSize(1280, 720), 15))
        for (works in listOf(true, false)) {
            val way = if (works) both else alone
            assertEquals(way, ways(fps = 60, works = works))
            assertEquals(way, ways(VideoSize(2560, 1440), works = works))
            assertEquals(way, ways(VideoSize(3840, 2160), works = works))
            assertEquals(way, ways(cutting = true, works = works))
            assertEquals(way, ways(behind = true, works = works))
        }
    }

    @Test
    fun the_largest_in_the_shape_of_the_sensor() {
        val sizes = listOf(VideoSize(4000, 2252), VideoSize(4000, 3000), VideoSize(640, 480), VideoSize(5000, 2812), VideoSize(320, 240))
        assertEquals(VideoSize(4000, 3000), photoSize(sizes))
        assertEquals(VideoSize(4032, 3024), photoSize(sizes + VideoSize(4032, 3024)))
        assertEquals("not quite, as some are", VideoSize(4624, 3468), photoSize(sizes + VideoSize(4624, 3468)))
        assertEquals(hd, photoSize(listOf(VideoSize(1280, 720), hd)))
        assertNull(photoSize(emptyList()))
        assertEquals(VideoSize(320, 240), smallSize(sizes + VideoSize(176, 144) + VideoSize(320, 180)))
        assertEquals(hd, smallSize(listOf(hd)))
    }

    @Test
    fun it_waits_for_light_and_focus() {
        val (found, searching) = CaptureResult.CONTROL_AE_STATE_CONVERGED to CaptureResult.CONTROL_AE_STATE_SEARCHING
        assertTrue(isSettled(null, null))
        assertTrue(isSettled(found, CaptureResult.CONTROL_AF_STATE_PASSIVE_FOCUSED))
        assertTrue("a lens that does not move", isSettled(found, CaptureResult.CONTROL_AF_STATE_INACTIVE))
        assertTrue("too dark, and there is no flash", isSettled(CaptureResult.CONTROL_AE_STATE_FLASH_REQUIRED, null))
        assertFalse(isSettled(searching, CaptureResult.CONTROL_AF_STATE_PASSIVE_FOCUSED))
        assertFalse(isSettled(found, CaptureResult.CONTROL_AF_STATE_PASSIVE_SCAN))
    }

    /** A made-up whole photo: every quarter of it of its own colour. */
    private fun whole(): ByteArray {
        val picture = Bitmap.createBitmap(400, 300, Bitmap.Config.ARGB_8888)
        for (y in 0 until 300) for (x in 0 until 400) {
            picture.setPixel(x, y, if (x < 200) (if (y < 150) Color.RED else Color.GREEN) else if (y < 150) Color.BLUE else Color.BLACK)
        }
        return ByteArrayOutputStream().also { picture.compress(Bitmap.CompressFormat.JPEG, 95, it) }.toByteArray()
    }

    private fun near(color: Int, seen: Int) =
        listOf(Color::red, Color::green, Color::blue).all { kotlin.math.abs(it(color) - it(seen)) < 40 }

    @Test
    fun the_part_that_is_seen_is_cut_out() {
        val whole = whole()
        assertSame("nothing to cut: as the camera made it", whole, Shot(whole, "").finished())
        assertNull(Shot(null, "").finished())
        // All the way to the right: blue above black.
        val cut = Shot(whole, "", CameraView(200, 1000, 0), turn = 1).finished()!!
        val seen = BitmapFactory.decodeByteArray(cut, 0, cut.size)
        assertEquals("the sensor's shape, half as large", 200 to 150, seen.width to seen.height)
        assertTrue(near(Color.BLUE, seen.getPixel(20, 20)) && near(Color.BLUE, seen.getPixel(180, 20)))
        assertTrue(near(Color.BLACK, seen.getPixel(20, 130)))
        for ((turn, said) in listOf(
            0 to ExifInterface.ORIENTATION_NORMAL, 1 to ExifInterface.ORIENTATION_ROTATE_90,
            2 to ExifInterface.ORIENTATION_ROTATE_180, 3 to ExifInterface.ORIENTATION_ROTATE_270,
        )) {
            val exif = ExifInterface(ByteArrayInputStream(Shot(whole, "", CameraView(150), turn).finished()!!))
            assertEquals(said, exif.getAttributeInt(ExifInterface.TAG_ORIENTATION, -1))
            assertNull("no place in it", exif.getAttribute(ExifInterface.TAG_GPS_LATITUDE))
        }
    }
}
