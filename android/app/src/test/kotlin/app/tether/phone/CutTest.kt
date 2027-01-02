package app.tether.phone

import android.opengl.Matrix
import app.tether.phone.camera.CameraFacts
import app.tether.phone.camera.CameraFacts.Facing
import app.tether.phone.camera.Cut
import app.tether.phone.camera.LensKind
import app.tether.phone.camera.Stamps
import app.tether.phone.camera.VideoSize
import app.tether.phone.camera.corners
import app.tether.phone.camera.cutOf
import app.tether.phone.camera.lensesOf
import app.tether.phone.camera.partOf
import app.tether.phone.camera.tapsApart
import app.tether.phone.camera.wholeFor
import app.tether.phone.link.CameraView
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** Which part Tether cuts out, where it lies in the camera's buffer, and which lenses are cut at all. */
@RunWith(RobolectricTestRunner::class)
class CutTest {
    private val whole = Cut(0f, 0f, 1f, 1f)
    /** What SurfaceTexture gives for an unturned buffer: its picture stands on its head. */
    private val upright = floatArrayOf(1f, 0f, 0f, 0f, 0f, -1f, 0f, 0f, 0f, 0f, 1f, 0f, 0f, 1f, 0f, 1f)

    private fun assertCut(what: String, want: Cut, got: Cut, by: Float = 1e-5f) {
        assertEquals("$what left", want.left, got.left, by)
        assertEquals("$what top", want.top, got.top, by)
        assertEquals("$what right", want.right, got.right, by)
        assertEquals("$what bottom", want.bottom, got.bottom, by)
    }

    @Test
    fun edges_middle_and_the_ends_of_the_zoom() {
        assertEquals(whole, cutOf(CameraView()))
        assertEquals("all of it cannot be moved", whole, cutOf(CameraView(100, 1000, -1000)))
        assertEquals("never more than all of it", whole, cutOf(CameraView(20, 1000, -1000)))
        assertCut("middle", Cut(0.25f, 0.25f, 0.75f, 0.75f), cutOf(CameraView(200)))
        assertCut("left, top", Cut(0f, 0f, 0.5f, 0.5f), cutOf(CameraView(200, -1000, -1000)))
        assertCut("right, bottom", Cut(0.875f, 0.875f, 1f, 1f), cutOf(CameraView(800, 1000, 1000)))
        assertCut("beyond", cutOf(CameraView(800, 1000, -1000)), cutOf(CameraView(800, 5000, -5000)))
        for (zoom in 101..800 step 7) for (place in -1000..1000 step 50) {
            val cut = cutOf(CameraView(zoom, place, -place))
            assertTrue("$zoom, $place", cut.left >= 0 && cut.top >= 0 && cut.right <= 1 && cut.bottom <= 1)
            assertEquals(100f / zoom, cut.right - cut.left, 1e-5f)
            // Where docs/camera.md says that its middle is.
            assertEquals(0.5f + place / 1000f * (1 - 100f / zoom) / 2, (cut.left + cut.right) / 2, 1e-5f)
        }
    }

    /** Going from the camera's own zoom to Tether's and back must not jump. */
    @Test
    fun the_same_part_as_the_camera_cuts_itself() {
        for ((w, h) in listOf(4000 to 3000, 4000 to 2000, 3840 to 2160)) {
            val (wide, high) = minOf(w.toDouble(), h * 16.0 / 9) to minOf(h.toDouble(), w * 9.0 / 16)
            for (zoom in listOf(101, 250, 800)) for (x in -1000..1000 step 500) for (y in -1000..1000 step 500) {
                val view = CameraView(zoom, x, y)
                val part = partOf(w, h, view)
                // Android takes the 16:9 in the middle of it.
                val (pw, ph) = minOf(part.width.toDouble(), part.height * 16.0 / 9) to minOf(part.height.toDouble(), part.width * 9.0 / 16)
                val left = (part.left + (part.width - pw) / 2 - (w - wide) / 2) / wide
                val top = (part.top + (part.height - ph) / 2 - (h - high) / 2) / high
                val own = Cut(left.toFloat(), top.toFloat(), (left + pw / wide).toFloat(), (top + ph / high).toFloat())
                assertCut("$w x $h $view", own, cutOf(view), 0.001f)
            }
        }
    }

    private fun turned(degrees: Float, mirrored: Boolean, then: FloatArray = upright): FloatArray {
        val turn = FloatArray(16)
        Matrix.setIdentityM(turn, 0)
        Matrix.translateM(turn, 0, 0.5f, 0.5f, 0f)
        Matrix.rotateM(turn, 0, degrees, 0f, 0f, 1f)
        if (mirrored) Matrix.scaleM(turn, 0, -1f, 1f, 1f)
        Matrix.translateM(turn, 0, -0.5f, -0.5f, 0f)
        return FloatArray(16).also { Matrix.multiplyMM(it, 0, then, 0, turn, 0) }
    }

    /**
     * Android tells how the picture would stand upright on the screen. The encoder is given it as the sensor has
     * it, the PC turns it: so however the sensor sits, the same part of the buffer is taken.
     */
    @Test
    fun a_sensor_that_lies_turned_or_mirrored_changes_nothing() {
        val cut = cutOf(CameraView(400, 1000, -300))
        assertCut("upright", cut, cut.within(upright))
        for (degrees in listOf(0f, 90f, 180f, 270f)) for (mirrored in listOf(false, true)) {
            assertCut("$degrees $mirrored", cut, cut.within(turned(degrees, mirrored)))
        }
    }

    @Test
    fun only_the_filled_part_of_a_buffer_counts() {
        // 1080 lines of picture in a buffer of 1088.
        val filled = 1080f / 1088
        val padded = floatArrayOf(1f, 0f, 0f, 0f, 0f, -filled, 0f, 0f, 0f, 0f, 1f, 0f, 0f, filled, 0f, 1f)
        for (matrix in listOf(padded, turned(90f, false, padded), turned(270f, true, padded))) {
            assertCut("all", Cut(0f, 0f, 1f, filled), whole.within(matrix))
            assertCut("lower half", Cut(0.5f, filled / 2, 1f, filled), cutOf(CameraView(200, 1000, 1000)).within(matrix))
        }
    }

    /** The drawing done by hand: every pixel of the picture is numbered. */
    @Test
    fun the_drawing_keeps_the_picture_upright() {
        val (w, h) = 64 to 36
        fun draw(cut: Cut): List<List<Int>> {
            val at = corners(cut)
            // As OpenGL: the four corners from the lower left one, and the first line of a window is its upper one.
            return (0 until 9).map { row ->
                (0 until 16).map { column ->
                    val s = (column + 0.5f) / 16
                    val t = 1 - (row + 0.5f) / 9
                    val u = (at[0] * (1 - s) + at[2] * s) * (1 - t) + (at[4] * (1 - s) + at[6] * s) * t
                    val v = (at[1] * (1 - s) + at[3] * s) * (1 - t) + (at[5] * (1 - s) + at[7] * s) * t
                    (v * h).toInt() * w + (u * w).toInt()
                }
            }
        }
        fun part(left: Int, top: Int) = (0 until 9).map { row -> (0 until 16).map { (top + row) * w + left + it } }
        assertEquals(part(0, 0), draw(cutOf(CameraView(400, -1000, -1000))))
        assertEquals(part(48, 0), draw(cutOf(CameraView(400, 1000, -1000))))
        assertEquals(part(0, 27), draw(cutOf(CameraView(400, -1000, 1000))))
        assertEquals(part(48, 27), draw(cutOf(CameraView(400, 1000, 1000))))
    }

    @Test
    fun made_smaller_every_pixel_of_the_camera_counts() {
        val from = VideoSize(3840, 2160)
        val to = VideoSize(1280, 720)
        // Three of the camera's to one: four places a quarter of one away from its middle.
        assertArrayEquals(floatArrayOf(1f / 1280 / 4, 1f / 720 / 4), tapsApart(whole, from, to), 1e-8f)
        assertArrayEquals("one to one", floatArrayOf(0f, 0f), tapsApart(cutOf(CameraView(300)), from, to), 0f)
        assertArrayEquals("made larger", floatArrayOf(0f, 0f), tapsApart(cutOf(CameraView(800)), from, to), 0f)
    }

    @Test
    fun the_encoder_hears_one_clock_that_never_goes_back() {
        // The camera may count the hours of sleep too, or come late with the first one.
        for (clock in listOf(0L, 9_000_000_000_000L, -5_000_000L)) {
            val stamps = Stamps()
            val first = 100_000_000_000L
            var last = 0L
            var now = 0L
            for (i in 0 until 50) {
                val taken = first + i * 33_000_000L
                // Those behind a late one are drawn at once after it.
                now = maxOf(now + 1_000_000, taken + if (i == 0) 200_000_000 else 60_000_000 + i % 3 * 1_000_000)
                val stamp = stamps.of(taken + clock, now, now)
                assertTrue("$clock, $i", stamp in (last + 1)..now)
                last = stamp
            }
            // The next one comes from the camera itself again, and is later than all of these.
            assertTrue(last <= first + 49 * 33_000_000L + 62_000_000)
        }
    }

    @Test
    fun the_time_of_a_picture_is_when_it_was_taken() {
        val slept = 9_000_000_000_000L
        for (clock in listOf(0L, slept)) {
            val stamps = Stamps()
            for (i in 0L until 50) {
                val taken = 100_000_000_000L + i * 33_000_000
                val now = taken + 40_000_000 + i % 5 * 9_000_000
                assertEquals("$clock, $i", taken, stamps.of(taken + clock, now, now + slept))
            }
        }
    }

    // Which lenses.

    private fun camera(
        id: String, mm: Float, sizes: List<Int>, facing: Facing = Facing.Back, moves: Boolean = false, rate: Double = 30.0,
        crop: Float = 8f, behind: List<CameraFacts> = emptyList(), across: ClosedFloatingPointRange<Float>? = null,
        cropsBehind: Boolean = false,
    ) = CameraFacts(
        id, facing, true, mm, 36f, 24f, 90, sizes.map { VideoSize(it / 9 * 16, it) to rate } + (VideoSize(4000, 3000) to 30.0),
        crop, moves, across, cropsBehind, behind,
    )

    private val small = listOf(360, 540, 720)
    private val upTo1080 = small + 1080
    private val upTo1440 = upTo1080 + 1440
    private val upTo4k = upTo1440 + 2160

    @Test
    fun which_lenses_are_cut() {
        val found = lensesOf(
            listOf(
                camera("0", 23f, upTo4k, across = 0.5f..10f), camera("1", 25f, upTo4k, Facing.Front), camera("2", 13f, upTo1080),
                camera("3", 69f, upTo1440), camera("4", 230f, small), camera("5", 46f, upTo4k, moves = true),
                camera("6", 115f, upTo4k, crop = 1f),
            ),
        ) { _, _ -> true }.all.associateBy { it.id }
        fun from(id: String) = found.getValue(id).let { if (it.wholes.isEmpty()) null else it.wholeFor(30).height }
        assertEquals(2160, from("0"))
        assertEquals(2160, from("1"))
        assertEquals("nothing larger than 1080 is still enough", 1080, from("2"))
        assertEquals(1440, from("3"))
        assertEquals("too little to cut from", null, from("4"))
        assertEquals("moves by itself", null, from("5"))
        assertEquals("has no zoom", null, from("6"))
        assertEquals(LensKind.Auto, found.getValue("0+").kind)
        assertEquals("all together: always the middle", null, from("0+"))

        val moved = CameraView(300, 500, -500)
        for ((id, moves) in mapOf("0" to true, "1" to true, "2" to true, "3" to true, "4" to false, "5" to true, "6" to false, "0+" to false)) {
            val lens = found.getValue(id)
            assertEquals(id, moves, lens.movable)
            if (moves) assertEquals(id, moved, lens.within(moved)) else assertEquals(id, 0 to 0, lens.within(moved).let { it.x to it.y })
        }
    }

    @Test
    fun the_pc_is_told_of_it_as_of_any_that_moves() {
        val told = lensesOf(listOf(camera("0", 23f, listOf(720, 1080)), camera("1", 25f, small, Facing.Front))) { _, _ -> true }.toJson()
        assertEquals(
            """[{"id":"0","front":false,"kind":"main","zoom":100,"most":800,"moves":true,"sizes":[720,1080]},""" +
                """{"id":"1","front":true,"kind":"front","zoom":100,"most":800,"sizes":[360,540,720]}]""",
            told,
        )
    }

    @Test
    fun one_behind_another_only_where_it_can_be_zoomed() {
        fun behind(crops: Boolean) = lensesOf(
            listOf(camera("0", 23f, upTo4k, behind = listOf(camera("2", 13f, upTo4k, cropsBehind = crops)))),
        ) { _, _ -> true }.all.first { it.id == "0.2" }
        assertTrue(behind(true).movable)
        assertFalse(behind(false).movable)
    }

    @Test
    fun the_whole_picture_as_large_as_its_rate_allows() {
        val lens = lensesOf(
            listOf(
                camera("0", 23f, emptyList()).copy(
                    sizes = listOf(
                        VideoSize(7680, 4320) to 30.0, VideoSize(3840, 2160) to 30.0, VideoSize(1920, 1080) to 60.0,
                        VideoSize(2560, 1440) to 24.0, VideoSize(1280, 720) to 60.0,
                    ),
                ),
            ),
        ) { _, _ -> true }.all.single()
        assertEquals("no larger than 4K", VideoSize(3840, 2160), lens.wholeFor(30))
        assertEquals(VideoSize(3840, 2160), lens.wholeFor(15))
        assertEquals(VideoSize(1920, 1080), lens.wholeFor(60))
        // The S23 Ultra's main camera: 60 works up to 1080 lines, and Android lists 30 for every size.
        val unlisted = lensesOf(listOf(camera("0", 23f, upTo4k))) { _, _ -> true }.all.single()
        assertEquals("softer, but not slower", VideoSize(1920, 1080), unlisted.wholeFor(60))
        assertEquals(VideoSize(3840, 2160), unlisted.wholeFor(30))
    }
}
