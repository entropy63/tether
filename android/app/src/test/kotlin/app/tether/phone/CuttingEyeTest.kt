package app.tether.phone

import android.graphics.SurfaceTexture
import android.os.Handler
import android.os.Looper
import android.view.Surface
import app.tether.phone.FakeSwitchEye.Did
import app.tether.phone.camera.CuttingEye
import app.tether.phone.camera.Eye
import app.tether.phone.camera.Lens
import app.tether.phone.camera.LensKind
import app.tether.phone.camera.Shot
import app.tether.phone.camera.VideoSize
import app.tether.phone.link.CameraView
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import java.time.Duration

/** When the camera zooms by itself, when Tether cuts, and the way from one to the other. */
@RunWith(RobolectricTestRunner::class)
class CuttingEyeTest {
    private val main = shadowOf(Looper.getMainLooper())
    private val encoder = Surface(SurfaceTexture(0))
    private val lens = Lens(
        "0", false, LensKind.Main, 1f, VideoSize.STEPS, "0", most = 800,
        wholes = listOf(VideoSize(1920, 1080) to 60.0, VideoSize(3840, 2160) to 30.0),
    )
    private val said = mutableListOf<String>()
    private val refused = mutableListOf<String>()
    private val cutters = mutableListOf<FakeCutter>()
    private lateinit var camera: FakeSwitchEye
    private val eye = CuttingEye(
        Handler(Looper.getMainLooper()),
        object : Eye.Events {
            override fun opened() = add("opened")
            override fun taken() = add("taken")
            override fun free() = add("free")
            override fun failed(error: String) = add(error)
            private fun add(what: String) {
                said += what
            }
        },
        camera = { FakeSwitchEye(it).also { made -> camera = made } },
        cutter = { FakeCutter(it, Surface(SurfaceTexture(0))).also(cutters::add) },
        refused = { lens, error -> refused += "${lens.id} $error" },
    )

    @After
    fun nothing_is_left() {
        eye.close()
        main.idle()
        assertTrue(cutters.all { it.stopped })
        assertTrue("nothing is planned", main.isIdle)
    }

    private val cutter get() = cutters.last()
    private val moved = CameraView(300, 400, 0)
    private fun pass(millis: Long) = main.idleFor(Duration.ofMillis(millis))

    /** In the middle first, then moved; the first cut picture is drawn. */
    private fun cutting(): FakeCutter {
        eye.open(lens, at(30), CameraView(300), encoder)
        eye.look(moved)
        cutter.events.ready(cutter.whole)
        cutter.events.drew()
        return cutter
    }

    @Test
    fun in_the_middle_the_camera_does_it_alone() {
        eye.open(lens, at(30), CameraView(), encoder)
        for (zoom in 100..800 step 100) eye.look(CameraView(zoom))
        // Nothing to be moved.
        eye.look(CameraView(100, 1000, 1000))
        assertEquals(Did.Open(encoder, CameraView()), camera.did[1])
        assertTrue(camera.did.drop(2).all { it is Did.Look })
        assertTrue(cutters.isEmpty())
        assertEquals(listOf("opened"), said)
    }

    @Test
    fun one_that_moves_by_itself_goes_on_as_before() {
        eye.open(lens.copy(moves = true, wholes = emptyList()), at(30), moved, encoder)
        eye.look(CameraView(500, -1000, 1000))
        assertEquals(listOf(Did.Close, Did.Open(encoder, moved), Did.Look(CameraView(500, -1000, 1000))), camera.did.toList())
        assertTrue(cutters.isEmpty())
    }

    @Test
    fun the_first_move_changes_the_way_and_opens_nothing_anew() {
        eye.open(lens, at(30), CameraView(300), encoder)
        eye.look(moved)
        assertEquals(VideoSize(3840, 2160), cutter.from)
        assertSame(encoder, cutter.to)
        assertEquals("the camera goes on until it can change", encoder, camera.target)
        cutter.events.ready(cutter.whole)
        // All of its picture from now on, on the other surface.
        assertEquals(Did.Switch(cutter.whole, CameraView()), camera.did.last())
        cutter.events.drew()
        val did = camera.did.size
        for (x in 400..1000 step 20) eye.look(CameraView(300, x, -x))
        assertEquals("a drag asks nothing of the camera", did, camera.did.size)
        assertEquals(CameraView(300, 1000, -1000), cutter.views.last())
        assertEquals(32, cutter.views.size)
        assertEquals(1, cutters.size)
        assertEquals(listOf("opened"), said)
        pass(60_000)
        assertFalse(cutter.stopped)
    }

    @Test
    fun what_comes_while_it_changes_is_not_lost() {
        eye.open(lens, at(30), CameraView(300), encoder)
        eye.look(moved)
        eye.look(CameraView(300, 900, 0))
        assertEquals(listOf(moved, CameraView(300, 900, 0)), cutter.views.toList())
        assertEquals(1, cutters.size)
    }

    @Test
    fun back_in_the_middle_the_camera_does_it_again() {
        for (back in listOf(CameraView(300), CameraView(100, 400, 0))) {
            val cutter = cutting()
            camera.atOnce = false
            eye.look(back)
            assertEquals(back, cutter.views.last())
            pass(900)
            assertEquals("not at once", null, cutter.letsGo)
            pass(200)
            assertEquals("Tether lets go of the encoder before the camera takes it", cutter.whole, camera.target)
            cutter.letsGo!!()
            assertEquals(Did.Switch(encoder, CameraView(back.zoom)), camera.did.last())
            assertFalse("the camera still draws on it", cutter.stopped)
            camera.ready()
            assertTrue(cutter.stopped)
            eye.look(CameraView(500))
            assertEquals(Did.Look(CameraView(500)), camera.did.last())
            eye.close()
            camera.atOnce = true
        }
    }

    @Test
    fun a_drag_through_the_middle_is_no_change() {
        val cutter = cutting()
        eye.look(CameraView(300))
        pass(900)
        eye.look(CameraView(300, -20, 0))
        pass(5_000)
        assertEquals(null, cutter.letsGo)
        // And the second time counts anew.
        eye.look(CameraView(300))
        pass(900)
        assertEquals(null, cutter.letsGo)
    }

    @Test
    fun in_the_middle_again_before_the_first_cut_picture() {
        eye.open(lens, at(30), CameraView(300), encoder)
        eye.look(moved)
        eye.look(CameraView(300))
        pass(1_500)
        cutter.events.ready(cutter.whole)
        assertEquals(null, cutter.letsGo)
        cutter.events.drew()
        pass(1_100)
        cutter.letsGo!!()
        assertEquals(Did.Switch(encoder, CameraView(300)), camera.did.last())
    }

    @Test
    fun moved_again_while_the_camera_takes_over() {
        val first = cutting()
        camera.atOnce = false
        eye.look(CameraView(300))
        pass(1_100)
        eye.look(CameraView(300, -500, 0))
        first.letsGo!!()
        // The camera has the middle for a moment: more it cannot.
        assertEquals(Did.Switch(encoder, CameraView(300)), camera.did.last())
        assertEquals(2, cutters.size)
        assertEquals(CameraView(300, -500, 0), cutter.views.last())
        cutter.events.ready(cutter.whole)
        camera.ready()
        assertTrue(first.stopped)
        assertFalse(cutter.stopped)
        assertEquals(cutter.whole, camera.target)
    }

    @Test
    fun opened_with_a_part_off_the_middle() {
        eye.open(lens, at(30), moved, encoder)
        assertTrue("not before there is something to draw on", camera.did.none { it is Did.Open })
        cutter.events.ready(cutter.whole)
        assertEquals(Did.Open(cutter.whole, CameraView()), camera.did.last())
        assertEquals(listOf("opened"), said)
        cutter.events.drew()
        pass(10_000)
        assertEquals(emptyList<String>(), refused)
    }

    @Test
    fun moved_while_the_camera_is_still_opening() {
        eye.open(lens, at(30), CameraView(300), encoder)
        eye.close()
        camera.opens = false
        eye.open(lens, at(30), CameraView(300), encoder)
        eye.look(moved)
        cutter.events.ready(cutter.whole)
        assertEquals(Did.Open(cutter.whole, CameraView()), camera.did.last())
        pass(4_000)
        assertEquals("that it does not open is not for the cutting", emptyList<String>(), refused)
        camera.events.failed("ERROR_CAMERA_DEVICE")
        assertEquals("ERROR_CAMERA_DEVICE", said.last())
    }

    private val photo = byteArrayOf(1, 2)
    private val shots = mutableListOf<Shot>()
    private fun press(turn: Int = 1) = eye.photo(turn) { shots += it }

    @Test
    fun a_photo_in_the_middle_is_the_cameras_own() {
        eye.open(lens, at(30), CameraView(300), encoder)
        press()
        assertEquals(Did.Photo(1, null), camera.did.last())
        // A drag meanwhile would end it: it comes after.
        eye.look(CameraView(400))
        eye.look(moved)
        assertEquals(Did.Photo(1, null), camera.did.last())
        assertEquals(0, cutters.size)
        camera.shoot(Shot(photo, "beside"))
        assertSame(photo, shots.single().jpeg)
        assertEquals(CameraView(), shots.single().part)
        assertEquals(listOf(moved), cutter.views.toList())
    }

    @Test
    fun a_photo_of_a_cut_picture_is_taken_whole() {
        val cutter = cutting()
        press(3)
        // The camera draws 4K for the cutting, and turns nothing: what is cut out of it is turned after that.
        assertEquals(Did.Photo(0, VideoSize(3840, 2160)), camera.did.last())
        eye.look(CameraView(300))
        pass(5_000)
        assertEquals("it does not go back meanwhile", null, cutter.letsGo)
        camera.shoot(Shot(photo, "alone"))
        assertEquals("the part that was seen when it was pressed", moved, shots.single().part)
        assertEquals(3, shots.single().turn)
        pass(1_100)
        cutter.letsGo!!()
        assertEquals(emptyList<String>(), refused)
    }

    @Test
    fun a_photo_waits_for_the_change_of_ways() {
        eye.open(lens, at(60), CameraView(300), encoder)
        eye.look(moved)
        press()
        cutter.events.ready(cutter.whole)
        assertTrue(camera.did.none { it is Did.Photo })
        cutter.events.drew()
        assertEquals(Did.Photo(0, VideoSize(1920, 1080)), camera.did.last())
        pass(3_000)
        assertEquals("it is not the cutting that is slow", emptyList<String>(), refused)
        camera.shoot(Shot(null, "alone LATE"))
        assertEquals(null, shots.single().jpeg)
        // And on the way back.
        eye.look(CameraView(300))
        pass(1_100)
        press()
        assertEquals(1, camera.did.count { it is Did.Photo })
        cutter.letsGo!!()
        assertEquals(listOf(Did.Switch(encoder, CameraView(300)), Did.Photo(1, null)), camera.did.takeLast(2))
        camera.shoot(Shot(photo, "beside"))
        // It does not work at all: then the camera alone.
        eye.look(moved)
        press()
        cutter.events.failed("EGL_DISPLAY")
        assertEquals(Did.Photo(1, null), camera.did.last())
    }

    @Test
    fun a_photo_ends_with_the_camera() {
        cutting()
        press()
        eye.close()
        eye.open(lens, at(30), CameraView(300), encoder)
        eye.look(moved)
        press()
        val made = cutters.size
        eye.close()
        press()
        assertEquals(listOf<ByteArray?>(null, null, null), shots.map { it.jpeg })
        assertEquals("nothing begins anew", made, cutters.size)
        assertEquals(1, camera.did.count { it is Did.Photo })
    }

    /** From then on the middle, and the video goes on. */
    private fun assertMiddleOnly(why: String) {
        assertEquals(listOf("0 $why"), refused)
        assertEquals("the video goes on", listOf("opened"), said.distinct())
        assertEquals(encoder, camera.target)
        val made = cutters.size
        eye.look(CameraView(400, 1000, 1000))
        assertEquals(Did.Look(CameraView(400)), camera.did.last())
        // Also opened anew with the lens as it was known before.
        eye.open(lens, at(30), moved, encoder)
        assertEquals(Did.Open(encoder, CameraView(300)), camera.did.last())
        assertEquals(made, cutters.size)
        assertTrue(cutters.all { it.stopped })
    }

    @Test
    fun no_opengl_while_it_runs() {
        eye.open(lens, at(30), CameraView(300), encoder)
        eye.look(moved)
        cutter.events.failed("EGL_DISPLAY")
        assertTrue(camera.did.none { it is Did.Switch })
        assertEquals(Did.Look(CameraView(300)), camera.did.last())
        assertMiddleOnly("EGL_DISPLAY")
    }

    @Test
    fun no_opengl_when_it_is_opened() {
        eye.open(lens, at(30), moved, encoder)
        cutter.events.failed("EGL_DISPLAY")
        assertEquals(Did.Open(encoder, CameraView(300)), camera.did.last())
        assertMiddleOnly("EGL_DISPLAY")
    }

    @Test
    fun opengl_breaks_later() {
        cutting().events.failed("EGL_WINDOW")
        cutter.letsGo!!()
        assertMiddleOnly("EGL_WINDOW")
    }

    @Test
    fun the_camera_refuses_its_large_picture() {
        eye.open(lens, at(30), CameraView(300), encoder)
        eye.look(moved)
        camera.refuses = "SESSION_REFUSED"
        cutter.events.ready(cutter.whole)
        cutter.letsGo!!()
        assertMiddleOnly("SESSION_REFUSED")
    }

    @Test
    fun no_cut_picture_comes() {
        eye.open(lens, at(30), moved, encoder)
        cutter.events.ready(cutter.whole)
        pass(2_100)
        cutter.letsGo!!()
        assertEquals(Did.Switch(encoder, CameraView(300)), camera.did.last())
        assertMiddleOnly("NO_CUT")
    }

    @Test
    fun another_app_takes_it_and_gives_it_back() {
        val cutter = cutting()
        camera.events.taken()
        assertEquals("taken", said.last())
        eye.close()
        assertTrue(cutter.stopped)
        assertEquals(Did.Close, camera.did.last())
        // Late news of what is gone.
        cutter.events.failed("EGL_WINDOW")
        cutter.events.drew()
        eye.look(CameraView(300, 1, 1))
        assertEquals(Did.Close, camera.did.last())
        assertEquals(emptyList<String>(), refused)
        eye.open(lens, at(30), moved, encoder)
        assertEquals(2, cutters.size)
    }

    @Test
    fun the_camera_breaks_while_it_is_cut() {
        cutting()
        camera.events.failed("CAMERA_DISCONNECTED")
        assertEquals("CAMERA_DISCONNECTED", said.last())
        assertEquals(emptyList<String>(), refused)
    }

    @Test
    fun another_lens_or_size_while_it_is_cut() {
        val first = cutting()
        val other = Surface(SurfaceTexture(0))
        eye.close()
        eye.open(lens.copy(id = "1", camera = "1"), at(60), CameraView(300, -1000, 0), other)
        assertTrue(first.stopped)
        assertSame(other, cutter.to)
        assertEquals(VideoSize(1920, 1080), cutter.from)
        first.events.ready(first.whole)
        assertTrue("the old one has no say", camera.did.none { it is Did.Open && it.target === first.whole })
    }

    @Test
    fun closed_in_every_state() {
        val steps = listOf<() -> Unit>(
            { eye.look(moved) }, { cutter.events.ready(cutter.whole) }, { cutter.events.drew() },
            { eye.look(CameraView(300)); pass(1_100) }, { camera.atOnce = false; cutter.letsGo!!() },
        )
        for (count in 0..steps.size) {
            camera.atOnce = true
            eye.open(lens, at(30), CameraView(300), encoder)
            steps.take(count).forEach { it() }
            eye.close()
            assertTrue("$count", cutters.all { it.stopped })
            val did = camera.did.size
            pass(10_000)
            cutters.lastOrNull()?.letsGo?.invoke()
            assertEquals("$count", did, camera.did.size)
        }
    }
}
