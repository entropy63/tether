package app.tether.phone

import app.tether.phone.camera.CameraRecord
import app.tether.phone.camera.Heat
import app.tether.phone.camera.Lens
import app.tether.phone.camera.LensKind
import app.tether.phone.camera.SendWindow
import app.tether.phone.camera.Video
import app.tether.phone.camera.VideoSize
import app.tether.phone.camera.deviceQuarter
import app.tether.phone.camera.heatOf
import app.tether.phone.camera.quarterTurns
import app.tether.phone.camera.videoFor
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class CameraLogicTest {
    @get:Rule val folder = TemporaryFolder()

    @Test
    fun upright_however_the_phone_is_held() {
        val held = listOf(0, 90, 180, 270)
        assertEquals(listOf(1, 2, 3, 0), held.map { quarterTurns(90, it, front = false) })
        assertEquals(listOf(3, 2, 1, 0), held.map { quarterTurns(270, it, front = true) })
        // A tablet whose sensors sit along its long side.
        assertEquals(listOf(0, 3, 2, 1), held.map { quarterTurns(0, it, front = true) })
    }

    @Test
    fun lying_flat_keeps_the_last() {
        assertEquals(90, deviceQuarter(-1, 90))
        assertEquals(listOf(0, 90, 270, 0), listOf(44, 46, 314, 316).map { deviceQuarter(it, 180) })
    }

    @Test
    fun androids_words_for_heat() {
        assertEquals(
            listOf(Heat.Fine, Heat.Fine, Heat.Warm, Heat.Hot, Heat.Critical, Heat.Critical, Heat.Critical),
            (0..6).map(::heatOf),
        )
    }

    private fun lens(vararg sizes: VideoSize) =
        Lens("0", false, LensKind.Main, 1f, sizes.toList().ifEmpty { VideoSize.STEPS }, "0")

    @Test
    fun heat_makes_it_smaller_then_slower() {
        val asked = VideoSize(1920, 1080)
        fun video(heat: Heat) = videoFor(lens(), asked, 8_000_000, heat)
        assertEquals(Video(asked, 30, 8_000_000), video(Heat.Fine))
        assertEquals(Video(VideoSize(1280, 720), 30, 4_000_000), video(Heat.Warm))
        assertEquals(Video(VideoSize(1280, 720), 15, 4_000_000), video(Heat.Hot))
        // There is nothing smaller.
        val one = lens(VideoSize(1280, 720))
        assertEquals(Video(VideoSize(1280, 720), 30, 4_000_000), videoFor(one, asked, 8_000_000, Heat.Warm))
    }

    @Test
    fun each_size_has_its_bits_and_never_more_than_the_pc_takes() {
        assertEquals(
            listOf(1, 2, 4, 8, 14, 28),
            VideoSize.STEPS.map { videoFor(lens(), it, Int.MAX_VALUE, Heat.Fine).bitrate / 1_000_000 },
        )
        assertEquals(3_000_000, videoFor(lens(), VideoSize(1280, 720), 3_000_000, Heat.Fine).bitrate)
    }

    @Test
    fun the_window_fills_and_drains() {
        val window = SendWindow(30)
        repeat(11) { window.sent() }
        assertFalse(window.full)
        window.sent()
        assertTrue(window.full)
        window.shown(5)
        assertFalse(window.full || window.half)
        window.shown(1)
        assertTrue(window.half)
        window.shown(100)
        repeat(12) { window.sent() }
        assertTrue("more answers than pictures count for nothing", window.full)
        val slow = SendWindow(5)
        repeat(3) { slow.sent() }
        assertFalse("never fewer than four", slow.full)
    }

    @Test
    fun the_record_stays_small_and_plain() {
        val file = File(folder.root, "record.txt")
        val record = CameraRecord(file) { 5 }
        repeat(150) { record.add(7, it.toLong(), "step", "$it") }
        record.add(7, 200, "failed", "CAMERA\nIN_USE" + "x".repeat(100))
        val lines = CameraRecord(file).text().lines()
        assertEquals(100, lines.size)
        assertEquals("5 7 +149 ms: step 149", lines[98])
        assertTrue(lines.last(), lines.last().startsWith("5 7 +200 ms: failed CAMERA IN_USExxx"))
        assertEquals("5 7 +200 ms: ".length + 60, lines.last().length)
    }

    @Test
    fun a_record_that_cannot_be_kept_stops_nothing() {
        val record = CameraRecord(folder.newFolder()) { 5 }
        record.add(7, 0, "open")
        assertEquals("5 7 +0 ms: open", record.text())
    }
}
