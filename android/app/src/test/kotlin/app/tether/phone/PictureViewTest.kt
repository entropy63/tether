package app.tether.phone

import androidx.compose.ui.geometry.Size
import app.tether.phone.ui.screen.onPicture
import app.tether.phone.ui.screen.pictureSize
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PictureViewTest {
    private fun near(expected: Pair<Float, Float>, was: Pair<Float, Float>) {
        assertEquals(expected.first, was.first, 0.5f)
        assertEquals(expected.second, was.second, 0.5f)
    }

    @Test
    fun all_of_the_picture_is_in_the_view() {
        near(683f to 384f, pictureSize(824f, 384f, 16f / 9))
        // Wider than the phone: the bars are above and below.
        near(824f to 232f, pictureSize(824f, 384f, 32f / 9))
        near(384f to 216f, pictureSize(384f, 824f, 16f / 9))
    }

    /** A monitor of 2560 by 1194 on a phone of 3088 by 1440, sent in 1080 lines. */
    @Test
    fun a_monitor_in_the_phones_shape_leaves_no_bar_to_speak_of() {
        val (width, height) = pictureSize(3088f, 1440f, 2314f / 1080)
        assertTrue("$width by $height", width > 3088 - 4 && height > 1440 - 4)
    }

    @Test
    fun the_buttons_are_on_the_picture_or_on_a_bar() {
        fun on(view: Size, shape: Float) = onPicture(view, shape, side = 58f, down = 116f)
        assertFalse(on(Size(824f, 384f), 16f / 9))
        // A phone of the PC's shape has no bars.
        assertTrue(on(Size(800f, 450f), 16f / 9))
        assertTrue(on(Size(824f, 384f), 2314f / 1080))
        // Upright, or a very wide screen: the bars are above and below.
        assertFalse(on(Size(384f, 824f), 16f / 9))
        assertTrue(on(Size(824f, 384f), 32f / 9))
    }
}
