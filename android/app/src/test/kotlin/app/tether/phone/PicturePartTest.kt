package app.tether.phone

import app.tether.phone.ui.screen.PicturePart
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** Which part of the PC's picture the small preview shows. */
class PicturePartTest {
    private val whole = PicturePart()

    private fun same(expected: PicturePart, now: PicturePart) {
        assertEquals("$now", expected.scale, now.scale, 0.0001f)
        assertEquals("$now", expected.left, now.left, 0.0001f)
        assertEquals("$now", expected.top, now.top, 0.0001f)
    }

    /** The picture reaches every edge of its box. */
    private fun covers(part: PicturePart) {
        assertTrue("$part", part.scale in 1f..5f)
        for (from in listOf(part.left, part.top)) {
            assertTrue("$part", from >= 0f && from + 1 / part.scale <= 1.00001f)
        }
    }

    /** Twice as large, its middle in the middle. */
    private val middle = whole.pinched(0.5f, 0.5f, 0.5f, 0.5f, 2f)

    @Test
    fun at_first_it_is_the_whole_picture() = same(PicturePart(1f, 0f, 0f), whole)

    @Test
    fun what_is_between_the_fingers_stays_there() {
        same(PicturePart(2f, 0.25f, 0.25f), middle)
        for ((x, y) in listOf(0.2f to 0.7f, 0f to 0f, 1f to 1f, 0.9f to 0.1f)) {
            val before = middle.pinched(0.5f, 0.5f, 0.55f, 0.45f, 1.1f)
            val after = before.pinched(x, y, x, y, 1.5f)
            assertEquals(before.left + x / before.scale, after.left + x / after.scale, 0.0001f)
            assertEquals(before.top + y / before.scale, after.top + y / after.scale, 0.0001f)
        }
    }

    @Test
    fun two_fingers_that_go_along_take_the_picture_with_them() =
        // A fifth of the box is a tenth of a picture twice as large.
        same(PicturePart(2f, 0.15f, 0.35f), middle.pinched(0.4f, 0.6f, 0.6f, 0.4f, 1f))

    @Test
    fun it_is_never_smaller_than_its_box_nor_larger_than_five_times() {
        same(whole, whole.pinched(0.3f, 0.3f, 0.3f, 0.3f, 0.2f))
        same(whole, middle.pinched(0.9f, 0.1f, 0.2f, 0.8f, 0.4f))
        assertEquals(5f, middle.pinched(0.5f, 0.5f, 0.5f, 0.5f, 9f).scale, 0f)
        // At the end of it the fingers may still go on, and nothing slides away.
        val most = whole.pinched(0.5f, 0.5f, 0.5f, 0.5f, 5f)
        same(most, most.pinched(0.5f, 0.5f, 0.5f, 0.5f, 1.3f))
    }

    @Test
    fun it_stops_at_every_edge() {
        same(PicturePart(2f, 0f, 0.25f), middle.moved(3f, 0f))
        same(PicturePart(2f, 0.5f, 0.25f), middle.moved(-3f, 0f))
        same(PicturePart(2f, 0.25f, 0f), middle.moved(0f, 3f))
        same(PicturePart(2f, 0.25f, 0.5f), middle.moved(0f, -3f))
    }

    @Test
    fun getting_smaller_at_an_edge_leaves_nothing_empty() {
        var part = whole.pinched(1f, 1f, 1f, 1f, 5f)
        repeat(40) {
            part = part.pinched(0f, 0f, 0f, 0f, 0.95f)
            covers(part)
        }
        same(whole, part)
    }

    @Test
    fun whatever_the_fingers_do_it_covers_its_box() {
        val random = java.util.Random(7)
        var part = whole
        repeat(5_000) {
            fun at() = random.nextFloat() * 1.4f - 0.2f
            part = when (random.nextInt(3)) {
                0 -> part.pinched(at(), at(), at(), at(), 0.6f + random.nextFloat())
                1 -> part.moved(at() - 0.5f, at() - 0.5f)
                else -> part.following(random.nextFloat(), random.nextFloat())
            }
            covers(part)
        }
    }

    @Test
    fun one_finger_moves_it_as_far_as_it_went() = same(PicturePart(2f, 0.2f, 0.3f), middle.moved(0.1f, -0.1f))

    @Test
    fun the_whole_picture_does_not_move() {
        same(whole, whole.moved(0.3f, -0.3f))
        assertSame(whole, whole.following(0.99f, 0.01f))
    }

    @Test
    fun a_pointer_well_inside_moves_nothing() {
        // Shown is 0.25 to 0.75, and 0.06 of that at each side is its edge.
        for (at in listOf(0.5f to 0.5f, 0.32f to 0.32f, 0.68f to 0.68f)) same(middle, middle.following(at.first, at.second))
    }

    @Test
    fun it_goes_just_as_far_as_the_pointer_needs() {
        same(PicturePart(2f, 0.24f, 0.25f), middle.following(0.3f, 0.5f))
        same(PicturePart(2f, 0.26f, 0.25f), middle.following(0.7f, 0.5f))
        same(PicturePart(2f, 0.25f, 0.04f), middle.following(0.5f, 0.1f))
        same(PicturePart(2f, 0.25f, 0.46f), middle.following(0.5f, 0.9f))
    }

    @Test
    fun it_follows_into_the_corners_and_no_further() {
        same(PicturePart(2f, 0f, 0f), middle.following(0f, 0f))
        same(PicturePart(2f, 0.5f, 0.5f), middle.following(1f, 1f))
    }

    @Test
    fun the_pointer_is_where_the_picture_has_it() {
        assertEquals(0.25f to 0.5f, whole.place(0.25f to 0.5f))
        val (x, y) = middle.place(0.25f to 0.75f)
        assertEquals(0f, x, 0.0001f)
        assertEquals(1f, y, 0.0001f)
    }

    /** Shares of the box, in pixels of a [wide] by [high] one: where the picture begins and ends. */
    private fun PicturePart.edges(wide: Float, high: Float) = listOf(
        -left * scale * wide, -top * scale * high, (1 - left) * scale * wide, (1 - top) * scale * high,
    )

    @Test
    fun a_wide_and_an_upright_picture_keep_their_shape_and_a_box_of_another_size_shows_the_same() {
        val part = whole.pinched(0.8f, 0.1f, 0.7f, 0.2f, 3f)
        for ((wide, high) in listOf(768f to 432f, 243f to 432f, 300f to 169f)) {
            val (left, top, right, bottom) = part.edges(wide, high)
            assertEquals(wide / high, (right - left) / (bottom - top), 0.001f)
            assertTrue(left <= 0f && top <= 0f && right >= wide - 0.01f && bottom >= high - 0.01f)
            // What was at 0.8 of the picture is at 0.7 of the box, however large that is.
            assertEquals(0.7f * wide, left + 0.8f * (right - left), 0.01f)
            assertEquals(0.2f * high, top + 0.1f * (bottom - top), 0.01f)
        }
    }
}
