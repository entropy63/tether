package app.tether.phone

import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.util.Range
import app.tether.phone.camera.Video
import app.tether.phone.camera.VideoSize
import app.tether.phone.camera.bestRange
import app.tether.phone.camera.videoFormat
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** What is asked of the camera and the encoder. Neither is there in a test. */
@RunWith(RobolectricTestRunner::class)
class VideoFormatTest {
    @Test
    fun what_the_encoder_is_asked_for() {
        for (video in listOf(
            Video(VideoSize(1280, 720), 30, 4_000_000), Video(VideoSize(3840, 2160), 30, 28_000_000),
            Video(VideoSize(1920, 1080), 60, 12_000_000, steady = true),
        )) {
            val format = videoFormat(video)
            assertEquals("video/avc", format.getString(MediaFormat.KEY_MIME))
            val numbers = mapOf(
                MediaFormat.KEY_WIDTH to video.size.width,
                MediaFormat.KEY_HEIGHT to video.size.height,
                MediaFormat.KEY_COLOR_FORMAT to MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface,
                MediaFormat.KEY_BIT_RATE to video.bitrate,
                MediaFormat.KEY_BITRATE_MODE to MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_CBR,
                MediaFormat.KEY_FRAME_RATE to video.fps,
                MediaFormat.KEY_I_FRAME_INTERVAL to 5,
                MediaFormat.KEY_MAX_B_FRAMES to 0,
                MediaFormat.KEY_LATENCY to 1,
                MediaFormat.KEY_PRIORITY to 0,
                MediaFormat.KEY_PREPEND_HEADER_TO_SYNC_FRAMES to 1,
                MediaFormat.KEY_COLOR_STANDARD to MediaFormat.COLOR_STANDARD_BT709,
                MediaFormat.KEY_COLOR_RANGE to MediaFormat.COLOR_RANGE_LIMITED,
                MediaFormat.KEY_COLOR_TRANSFER to MediaFormat.COLOR_TRANSFER_SDR_VIDEO,
            )
            assertEquals(numbers, numbers.mapValues { format.getInteger(it.key) })
        }
    }

    private fun range(low: Int, high: Int) = Range(low, high)

    @Test
    fun more_light_in_a_dark_room() {
        val phone = listOf(range(15, 15), range(15, 30), range(30, 30), range(7, 30))
        assertEquals(range(7, 30), bestRange(phone, 30, false))
        assertEquals(range(15, 15), bestRange(phone, 15, false))
        assertEquals(range(10, 60), bestRange(listOf(range(10, 60)), 30, false))
        assertNull(bestRange(emptyList(), 30, false))
    }

    @Test
    fun a_steady_rate_is_never_slower() {
        val phone = listOf(range(10, 10), range(7, 15), range(15, 15), range(24, 24), range(7, 30), range(30, 30))
        for (fps in listOf(15, 24, 30)) assertEquals(range(fps, fps), bestRange(phone, fps, true))
        // Such a lens does not tell 24, so it is not asked for it; but if it were, it would still give pictures.
        assertEquals(range(30, 30), bestRange(listOf(range(15, 15), range(30, 30)), 24, true))
        assertNull(bestRange(emptyList(), 30, true))
        // Not listed, and asked for all the same.
        assertEquals(range(60, 60), bestRange(phone, 60, true))
    }
}
