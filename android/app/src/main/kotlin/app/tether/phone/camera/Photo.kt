package app.tether.phone.camera

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapRegionDecoder
import android.graphics.Rect
import android.hardware.camera2.CaptureResult
import app.tether.phone.link.CameraView
import java.io.ByteArrayOutputStream
import kotlin.math.abs

/*
 * A photo while the camera sends video. An output for photos that is always there would cost memory and may take the
 * 60 pictures a second away, so it is there only for the moment: "A photo" in docs/camera.md.
 */

/** A photo, or why there is none. Nothing of it is ever written to this device. */
class Shot(
    val jpeg: ByteArray?,
    /** For [CameraRecord]: how it was taken, or Android's word for what went wrong. */
    val how: String,
    /** Only this part of it was meant, and is still to be cut out: see [finished]. */
    val part: CameraView = CameraView(),
    /** Quarter turns to the right that make the cut one upright. In a whole one the camera says it itself. */
    val turn: Int = 0,
)

enum class PhotoWay(val word: String) {
    /** The video and the photo from one session: the video goes on. */
    Beside("beside"),
    /** The photo, and a small picture only for exposure and focus. The video stands still meanwhile. */
    Alone("alone"),
}

/**
 * How to try it, the best first. Android promises the largest photo beside a picture of up to 1080 lines at 30 a second
 * from any camera; of everything else it says itself whether it [works]. [drawn]: what the camera draws now.
 */
fun photoWays(drawn: VideoSize, fps: Int, cutting: Boolean, behind: Boolean, works: () -> Boolean): List<PhotoWay> {
    val promised = !cutting && !behind && fps <= RATE && drawn.height <= 1080
    return if (promised || works()) PhotoWay.entries else listOf(PhotoWay.Alone)
}

private val VideoSize.isPhoto get() = abs(width * 3 - height * 4) <= height / 16

/** The largest in 4:3, the shape of the sensor; the largest of all if it has none. */
fun photoSize(sizes: List<VideoSize>): VideoSize? =
    sizes.filter { it.isPhoto }.maxByOrNull { it.pixels } ?: sizes.maxByOrNull { it.pixels }

/** For exposure and focus alone: nobody sees it. */
fun smallSize(sizes: List<VideoSize>): VideoSize? =
    sizes.filter { it.width >= 320 }.minWithOrNull(compareBy({ !it.isPhoto }, { it.pixels }))

/** Exposure and focus have found their place, as far as the camera speaks of them. */
fun isSettled(exposure: Int?, focus: Int?): Boolean = when (exposure) {
    null, CaptureResult.CONTROL_AE_STATE_CONVERGED, CaptureResult.CONTROL_AE_STATE_LOCKED,
    CaptureResult.CONTROL_AE_STATE_FLASH_REQUIRED,
    -> true
    else -> false
} && when (focus) {
    CaptureResult.CONTROL_AF_STATE_PASSIVE_SCAN, CaptureResult.CONTROL_AF_STATE_ACTIVE_SCAN,
    CaptureResult.CONTROL_AF_STATE_PASSIVE_UNFOCUSED,
    -> false
    else -> true
}

const val PHOTO_QUALITY = 97

/** The JPEG as it goes to the PC. Takes a moment when there is something to cut. `null`: there is none. */
fun Shot.finished(): ByteArray? {
    val whole = jpeg ?: return null
    if (part.zoom <= ZOOM_UNIT) return whole
    val decoder = BitmapRegionDecoder.newInstance(whole, 0, whole.size)
    try {
        val (left, top, width, height) = partOf(decoder.width, decoder.height, part)
        // More than this would not fit into the memory of an app.
        val options = BitmapFactory.Options().apply { if (width.toLong() * height > MOST_PIXELS) inSampleSize = 2 }
        val cut = decoder.decodeRegion(Rect(left, top, left + width, top + height), options) ?: return null
        val out = ByteArrayOutputStream(whole.size / 2)
        val done = cut.compress(Bitmap.CompressFormat.JPEG, PHOTO_QUALITY, out)
        cut.recycle()
        return if (done) turned(out.toByteArray(), turn) else null
    } finally {
        decoder.recycle()
    }
}

/** [jpeg] with a note on how it is to be turned, in quarters to the right. */
fun turned(jpeg: ByteArray, turn: Int): ByteArray {
    val orientation = byteArrayOf(1, 6, 3, 8)[Math.floorMod(turn, 4)]
    // Exif with this one thing in it, big-endian: nothing of the place, the device or the time.
    val exif = byteArrayOf(-1, 0xe1.toByte(), 0, 34) + "Exif".toByteArray() + byteArrayOf(0, 0) + "MM".toByteArray() +
        byteArrayOf(0, 42, 0, 0, 0, 8, 0, 1, 1, 0x12, 0, 3, 0, 0, 0, 1, 0, orientation, 0, 0, 0, 0, 0, 0)
    return jpeg.copyOf(2) + exif + jpeg.copyOfRange(2, jpeg.size)
}

private const val MOST_PIXELS = 24_000_000L
