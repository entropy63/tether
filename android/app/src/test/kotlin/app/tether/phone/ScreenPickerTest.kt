package app.tether.phone

import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.tether.phone.screen.PcScreen
import app.tether.phone.ui.screen.ScreenBox
import app.tether.phone.ui.screen.ScreenPicker
import app.tether.phone.ui.screen.place
import app.tether.phone.ui.theme.TetherTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class ScreenPickerTest {
    @get:Rule val compose = createComposeRule()

    private fun pc(id: Int, x: Int, y: Int, w: Int = 1920, h: Int = 1080) = PcScreen(id, "Screen ${id + 1}", id == 0, x, y, w, h)

    private fun check(boxes: List<ScreenBox>, width: Float = 340f) {
        boxes.forEach {
            assertTrue("$it", it.width >= 47.9f && it.height >= 47.9f)
            assertTrue("$it", it.x >= -0.1f && it.x + it.width <= width + 0.1f && it.y >= -0.1f)
        }
        for (a in boxes) for (b in boxes) if (a !== b) {
            val apart = a.x + a.width <= b.x + 0.1f || b.x + b.width <= a.x + 0.1f ||
                a.y + a.height <= b.y + 0.1f || b.y + b.height <= a.y + 0.1f
            assertTrue("$a over $b", apart)
        }
    }

    @Test
    fun they_stand_as_windows_has_them_and_to_scale() {
        val (main, second) = place(listOf(pc(0, 0, 0, 2560, 1440), pc(1, -1920, 0)), 340f, 200f).also(::check)
        assertEquals(0f, second.x, 0.1f)
        assertEquals(second.width, main.x, 0.1f)
        assertEquals(2560f / 1920, main.width / second.width, 0.01f)
        assertEquals(16f / 9, main.width / main.height, 0.01f)
        val (upper, lower) = place(listOf(pc(0, 0, 0), pc(1, 0, 1080)), 340f, 200f).also(::check)
        assertEquals(upper.height, lower.y, 0.1f)
        assertEquals(200f, lower.y + lower.height, 0.1f)
    }

    @Test
    fun very_uneven_ones_can_still_be_touched() {
        check(place(listOf(pc(0, 0, 0, 7680, 2160), pc(1, 7680, 0, 800, 480)), 340f, 200f))
        check(place((0..5).map { pc(it, it * 1920, 0) }, 340f, 200f))
        check(place(listOf(pc(0, 0, 0, 5120, 1440), pc(1, 5120, 0, 1080, 1920), pc(2, 0, 1440, 640, 480)), 340f, 200f))
    }

    @Test
    fun what_is_too_small_grows_no_more_than_it_must() {
        // Six in a row are 32 high to scale: a finger needs 48, not all the room there is.
        place((0..5).map { pc(it, it * 1920, 0) }, 340f, 200f).forEach { assertTrue("$it", it.height <= 54f) }
        val (large, small) = place(listOf(pc(0, 0, 0, 7680, 2160), pc(1, 7680, 0, 800, 480)), 340f, 200f)
        assertTrue("$large", large.width > 2 * large.height)
        assertTrue("$small", small.width < 60f && small.height < 60f)
    }

    @Test
    fun upright_apart_and_staggered_ones_stand_as_they_do_on_the_desk() {
        val (wide, upright) = place(listOf(pc(0, 0, 0, 2560, 1440), pc(1, 2560, -240, 1080, 1920)), 340f, 200f).also(::check)
        assertEquals(wide.x + wide.width, upright.x, 0.1f)
        assertEquals(9f / 16, upright.width / upright.height, 0.01f)
        assertTrue("$wide $upright", upright.y < wide.y && upright.y + upright.height > wide.y + wide.height)

        // The room of a third between them stays empty.
        val (left, right) = place(listOf(pc(0, 0, 0), pc(1, 3840, 0)), 340f, 200f).also(::check)
        assertEquals(left.width, right.x - left.x - left.width, 0.1f)
        assertEquals(left.width, right.width, 0.1f)

        val steps = place((0..2).map { pc(it, it * 1920, it * 540) }, 340f, 200f).also(::check)
        for ((a, b) in steps.zipWithNext()) {
            assertEquals(a.x + a.width, b.x, 0.1f)
            assertEquals(a.y + a.height / 2, b.y, 0.5f)
        }
    }

    @Test
    fun one_alone_and_none_at_all() {
        val (only) = place(listOf(pc(0, 0, 0)), 340f, 200f).also(::check)
        assertEquals(16f / 9, only.width / only.height, 0.01f)
        assertTrue(place(emptyList(), 340f, 200f).isEmpty())
    }

    @Test
    fun without_sizes_or_places_they_are_equal_and_in_a_row() {
        for (screens in listOf((0..2).map { pc(it, 0, 0, 0, 0) }, (0..2).map { pc(it, 0, 0) })) {
            val boxes = place(screens, 340f, 200f).also(::check)
            assertEquals(1, boxes.map { it.width to it.y }.distinct().size)
            assertEquals(listOf(0, 1, 2), boxes.sortedBy { it.x }.map { it.screen.id })
        }
    }

    @Test
    fun a_tap_shows_that_screen_and_the_one_shown_is_marked() {
        val picked = mutableListOf<Int>()
        compose.setContent {
            TetherTheme(dark = true) { Column { ScreenPicker(listOf(pc(0, 0, 0), pc(1, 1920, 0)), 0) { picked += it } } }
        }
        compose.onNodeWithText("Screen 1", substring = true).assertIsSelected()
        compose.onNodeWithText("Screen 2", substring = true).assertIsNotSelected().performClick()
        assertEquals(listOf(1), picked)
    }

    private fun shown(screens: List<PcScreen>, direction: LayoutDirection = LayoutDirection.Ltr) = compose.setContent {
        CompositionLocalProvider(LocalLayoutDirection provides direction) {
            TetherTheme(dark = true) { Column { ScreenPicker(screens, 0) {} } }
        }
    }

    private fun left(text: String) = compose.onNodeWithText(text).getUnclippedBoundsInRoot().left

    @Test
    fun what_is_on_the_left_of_the_desk_is_on_the_left_in_arabic_too() {
        shown(listOf(pc(0, 0, 0), pc(1, -1920, 0)), LayoutDirection.Rtl)
        assertTrue(left("Screen 2") < left("Screen 1"))
        // The title is where the language has it.
        assertTrue(left("Screen to show") > 100.dp)
    }

    @Test
    fun more_than_fit_begin_at_the_left_in_arabic_too() {
        shown((0..11).map { pc(it, it * 1920, 0) }, LayoutDirection.Rtl)
        assertTrue(left("Screen 1") in 0.dp..48.dp)
        assertTrue(left("Screen 12") > 412.dp)
    }

    @Test
    fun it_says_they_are_placed_as_on_the_pc_only_if_they_are() {
        var screens by mutableStateOf(listOf(pc(0, 0, 0), pc(1, 1920, 0)))
        compose.setContent { TetherTheme(dark = true) { Column { ScreenPicker(screens, 0) {} } } }
        compose.onNodeWithText("Placed as they are on your PC. Tap one.").assertExists()
        screens = listOf(pc(0, 0, 0, 0, 0), pc(1, 0, 0, 0, 0))
        compose.waitForIdle()
        compose.onNodeWithText("Placed as they are on your PC. Tap one.").assertDoesNotExist()
        compose.onNodeWithText("Tap one.").assertExists()
    }
}
