package app.tether.phone

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import app.tether.phone.ui.screen.Slide
import app.tether.phone.ui.screen.follow
import app.tether.phone.ui.screen.onPicture
import app.tether.phone.ui.screen.pictureSize
import app.tether.phone.ui.screen.startAt
import app.tether.phone.ui.screen.within
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.roundToInt

class FillViewTest {
    private fun near(expected: Pair<Float, Float>, was: Pair<Float, Float>) {
        assertEquals(expected.first, was.first, 0.5f)
        assertEquals(expected.second, was.second, 0.5f)
    }

    @Test
    fun fit_shows_all_of_it_and_fill_leaves_no_bar() {
        near(683f to 384f, pictureSize(824f, 384f, 16f / 9, fill = false))
        near(824f to 463.5f, pictureSize(824f, 384f, 16f / 9, fill = true))
        near(824f to 515f, pictureSize(824f, 384f, 16f / 10, fill = true))
        // Wider than the phone: some of its width is lost instead.
        near(1365f to 384f, pictureSize(824f, 384f, 32f / 9, fill = true))
        near(824f to 1465f, pictureSize(824f, 384f, 9f / 16, fill = true))
        // About 83% of the height of a 16:9 screen is seen on a 19.3:9 phone.
        assertEquals(0.83f, 384f / pictureSize(824f, 384f, 16f / 9, true).second, 0.005f)
    }

    @Test
    fun the_picture_follows_the_pointer_only_near_an_edge_and_never_past_its_own() {
        val (view, picture) = 400f to 600f
        // In the middle of the view: still.
        assertEquals(-100f, follow(-100f, view, picture, 0.5f), 0.01f)
        // 60 (15%) from the lower edge of the view is as near as it gets.
        assertEquals(400f - 60 - 0.8f * 600, follow(-100f, view, picture, 0.8f), 0.01f)
        assertEquals(60f - 0.2f * 600, follow(-150f, view, picture, 0.2f), 0.01f)
        assertEquals(-200f, follow(-100f, view, picture, 1f), 0.01f)
        assertEquals(0f, follow(-100f, view, picture, 0f), 0.01f)
    }

    @Test
    fun a_side_with_nothing_to_slide_stays_in_the_middle() {
        assertEquals(50f, follow(-30f, 400f, 300f, 1f), 0.01f)
        assertEquals(50f, within(-30f, 400f, 300f), 0.01f)
        assertEquals(0f, startAt(400f, 400f, 0.9f), 0.01f)
    }

    @Test
    fun it_starts_at_the_pointer_or_in_the_middle() {
        assertEquals(-100f, startAt(400f, 600f, null), 0.01f)
        assertEquals(-200f, startAt(400f, 600f, 0.9f), 0.01f)
        assertEquals(-40f, startAt(400f, 600f, 0.4f), 0.01f)
    }

    @Test
    fun wherever_the_pointer_goes_it_is_seen() {
        var at = startAt(384f, 463.5f, null)
        for (step in 0..200) {
            val pointer = (step % 100) / 99f
            at = follow(at, 384f, 463.5f, pointer)
            val seen = at + pointer * 463.5f
            assertTrue("$pointer at $seen", seen in -0.1f..384.1f)
        }
    }

    // The numbers of a phone lying down, 824 by 384, with a PC screen of 16:9.
    private val lying = IntSize(824, 384)
    private val filled = IntSize(824, 464)
    private var pointer: Pair<Float, Float>? = null

    private fun Slide.top(view: IntSize = lying, picture: IntSize = filled, follow: Boolean = true) =
        place(view, picture, { pointer }, follow).y

    @Test
    fun without_a_pointer_the_view_stays_where_it_is() {
        val slide = Slide()
        pointer = 0.5f to 1f
        assertEquals(-80, slide.top())
        pointer = null
        assertEquals(-80, slide.top())
        // Back in the middle of what is seen: still no reason to move.
        pointer = 0.5f to 0.5f
        assertEquals(-80, slide.top())
    }

    @Test
    fun the_same_pointer_gives_the_same_place_however_often_it_is_placed() {
        val slide = Slide()
        pointer = 0.5f to 0.5f
        assertEquals(-40, slide.top())
        pointer = 0.5f to 0.8f
        val once = slide.top()
        assertEquals(-45, once)
        repeat(1_000) { assertEquals(once, slide.top()) }
    }

    @Test
    fun the_keyboard_keeps_the_middle_of_the_view_and_gives_the_place_back() {
        val typing = IntSize(824, 150)
        val slide = Slide()
        assertEquals(-40, slide.top(follow = false))
        slide.by(Offset(0f, -20f))
        assertEquals(-60, slide.top(follow = false))
        // 252 of the picture is in the middle, also in the room left.
        assertEquals(75 - 252, slide.top(typing, follow = false))
        assertEquals(-60, slide.top(follow = false))
        // As a touchpad the pointer is in sight in that room too: 15% of 150 from its edge.
        pointer = 0.5f to 1f
        assertEquals(150 - 464, slide.top(typing))
        pointer = 0.5f to 0.3f
        assertEquals((22.5f - 0.3f * 464).roundToInt(), slide.top(typing))
    }

    @Test
    fun begun_upright_it_starts_at_the_pointer_when_the_phone_lies_down() {
        val slide = Slide()
        pointer = 0.5f to 0.9f
        assertEquals(0, slide.top(IntSize(384, 824), IntSize(1465, 824), follow = false))
        assertEquals(-80, slide.top(follow = false))
    }

    @Test
    fun until_there_is_a_picture_it_begins_wherever_the_pointer_is_by_then() {
        val slide = Slide()
        fun top(seen: Boolean) = slide.place(lying, filled, { pointer }, follow = false, seen).y
        assertEquals(-40, top(seen = false))
        pointer = 0.5f to 0.9f
        assertEquals(-80, top(seen = false))
        assertEquals(-80, top(seen = true))
        pointer = 0.5f to 0f
        assertEquals(-80, top(seen = true))
        // The picture starts again: it was seen once.
        assertEquals(-80, top(seen = false))
    }

    @Test
    fun by_touch_the_pointer_moves_nothing() {
        val slide = Slide()
        assertEquals(-40, slide.top(follow = false))
        pointer = 0.5f to 1f
        assertEquals(-40, slide.top(follow = false))
    }

    @Test
    fun it_is_pushed_no_further_than_its_edges_and_comes_back_at_once() {
        val slide = Slide()
        slide.top(follow = false)
        slide.by(Offset(30f, 500f))
        assertEquals(IntOffset(0, 0), slide.place(lying, filled, { null }, false))
        slide.by(Offset(0f, -10f))
        assertEquals(-10, slide.top(follow = false))
    }

    @Test
    fun a_screen_of_the_phones_own_shape_has_nothing_to_slide() {
        near(824f to 384f, pictureSize(824f, 384f, 824f / 384, fill = true))
        pointer = 0f to 1f
        assertEquals(IntOffset.Zero, Slide().place(lying, lying, { pointer }, true))
    }

    @Test
    fun an_upright_screen_is_reached_from_top_to_bottom() {
        val slide = Slide()
        val upright = IntSize(824, 1465)
        pointer = 0.5f to 0f
        assertEquals(0, slide.top(picture = upright))
        pointer = 0.5f to 1f
        assertEquals(384 - 1465, slide.top(picture = upright))
    }

    @Test
    fun the_buttons_are_on_the_picture_or_on_a_bar() {
        fun on(view: Size, shape: Float, fill: Boolean = false) = onPicture(view, shape, fill, side = 58f, down = 116f)
        assertFalse(on(Size(824f, 384f), 16f / 9))
        assertTrue(on(Size(824f, 384f), 16f / 9, fill = true))
        // A phone of the PC's shape has no bars.
        assertTrue(on(Size(800f, 450f), 16f / 9))
        // Upright, or a very wide screen: the bars are above and below.
        assertFalse(on(Size(384f, 824f), 16f / 9))
        assertTrue(on(Size(824f, 384f), 32f / 9))
    }
}
