package app.tether.phone.clip

import android.graphics.Bitmap
import android.graphics.ImageDecoder
import androidx.core.graphics.scale
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import kotlin.math.sqrt

/** A copied picture as the history takes it: a PNG and a small PNG for the list. */
class Picture(val png: ByteArray, val thumb: ByteArray)

object Images {
    /**
     * Decode what another app handed over and write it again as PNG, which also drops
     * what was hidden in the file (where a photo was taken, for one). `null` when it is
     * not a picture Android can read, or too big.
     */
    fun prepare(source: ByteArray): Picture? = try {
        var bitmap = decode(source, CaptureLimits.IMAGE_PIXELS)
        var png = png(bitmap)
        while (png.size > CaptureLimits.IMAGE_PNG_BYTES) {
            bitmap = scaled(bitmap, maxOf(bitmap.width, bitmap.height) * 3 / 4)
            png = png(bitmap)
        }
        val small = if (maxOf(bitmap.width, bitmap.height) > CaptureLimits.THUMB_SIDE) {
            scaled(bitmap, CaptureLimits.THUMB_SIDE)
        } else {
            bitmap
        }
        Picture(png, png(small))
    } catch (e: Exception) {
        null
    } catch (e: OutOfMemoryError) {
        null
    }

    /** ImageDecoder turns a photo the way its camera meant it, which BitmapFactory does not. */
    private fun decode(source: ByteArray, pixels: Long): Bitmap =
        ImageDecoder.decodeBitmap(ImageDecoder.createSource(ByteBuffer.wrap(source))) { decoder, info, _ ->
            decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            val width = info.size.width
            val height = info.size.height
            val has = width.toLong() * height
            if (has > pixels) {
                val by = sqrt(pixels.toDouble() / has)
                decoder.setTargetSize((width * by).toInt().coerceAtLeast(1), (height * by).toInt().coerceAtLeast(1))
            }
        }

    private fun scaled(bitmap: Bitmap, longest: Int): Bitmap {
        val by = longest.toDouble() / maxOf(bitmap.width, bitmap.height)
        return bitmap.scale(
            (bitmap.width * by).toInt().coerceAtLeast(1),
            (bitmap.height * by).toInt().coerceAtLeast(1),
        )
    }

    private fun png(bitmap: Bitmap): ByteArray = ByteArrayOutputStream().use { out ->
        check(bitmap.compress(Bitmap.CompressFormat.PNG, 100, out))
        out.toByteArray()
    }
}
