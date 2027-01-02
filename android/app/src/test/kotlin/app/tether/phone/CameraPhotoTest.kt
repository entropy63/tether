package app.tether.phone

import android.content.Context
import android.graphics.ImageFormat
import android.graphics.Rect
import android.graphics.SurfaceTexture
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.CaptureResult
import android.hardware.camera2.params.OutputConfiguration
import android.hardware.camera2.params.SessionConfiguration
import android.os.Handler
import android.os.Looper
import android.util.Size
import android.view.Surface
import app.tether.phone.camera.CameraDoors
import app.tether.phone.camera.CameraEye
import app.tether.phone.camera.Eye
import app.tether.phone.camera.Lens
import app.tether.phone.camera.LensKind
import app.tether.phone.camera.Sheet
import app.tether.phone.camera.Shot
import app.tether.phone.camera.VideoSize
import app.tether.phone.link.CameraView
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowCameraCharacteristics
import org.robolectric.shadows.ShadowTotalCaptureResult
import org.robolectric.shadows.StreamConfigurationMapBuilder
import java.time.Duration

/** A photo on Robolectric's pretend camera, whose sessions are made or refused as the test says. */
@RunWith(RobolectricTestRunner::class)
class CameraPhotoTest {
    private companion object {
        /** What a camera itself calls ImageFormat.JPEG. */
        const val JPEG = 0x21
    }

    /** Of one session: what the camera was asked for. */
    private class Made(val surfaces: List<Surface>, val outputs: List<OutputConfiguration>, val told: CameraCaptureSession.StateCallback) :
        CameraCaptureSession() {
        var repeating: CaptureRequest? = null
        var watches: CaptureCallback? = null
        var still: CaptureRequest? = null
        var stillTold: CaptureCallback? = null
        lateinit var camera: CameraDevice
        override fun getDevice() = camera
        override fun prepare(surface: Surface) = Unit
        override fun finalizeOutputConfigurations(outputConfigs: List<OutputConfiguration>) = Unit
        override fun capture(request: CaptureRequest, listener: CaptureCallback?, handler: Handler?): Int {
            still = request
            stillTold = listener
            return 1
        }
        override fun captureBurst(requests: List<CaptureRequest>, listener: CaptureCallback?, handler: Handler?) = 1
        override fun setRepeatingRequest(request: CaptureRequest, listener: CaptureCallback?, handler: Handler?): Int {
            repeating = request
            watches = listener
            return 1
        }
        override fun setRepeatingBurst(requests: List<CaptureRequest>, listener: CaptureCallback?, handler: Handler?) = 1
        override fun stopRepeating() = Unit
        override fun abortCaptures() = Unit
        override fun isReprocessable() = false
        override fun getInputSurface(): Surface? = null
        override fun close() = Unit
    }

    private val main = shadowOf(Looper.getMainLooper())
    private val sessions = mutableListOf<Made>()
    private val sheets = mutableListOf<Surface>()
    private val closed = mutableListOf<Surface>()
    private val sizes = mutableListOf<VideoSize>()
    private var got: ((ByteArray) -> Unit)? = null
    /** Answers to the next sessions; after that all are made. `null`: none at all. */
    private val answers = ArrayDeque<Boolean?>()
    private var promises: Boolean? = null
    private var asked = 0

    private val doors = object : CameraDoors() {
        override fun session(camera: CameraDevice, asked: SessionConfiguration) {
            val made = Made(asked.outputConfigurations.map { it.surface!! }, asked.outputConfigurations, asked.stateCallback)
            made.camera = camera
            sessions += made
            val answer = if (answers.isEmpty()) true else answers.removeFirst()
            if (answer != null) asked.executor.execute { if (answer) made.told.onConfigured(made) else made.told.onConfigureFailed(made) }
        }

        override fun promises(camera: CameraDevice, asked: SessionConfiguration): Boolean {
            this@CameraPhotoTest.asked++
            return promises ?: throw UnsupportedOperationException()
        }

        override fun jpeg(size: VideoSize, handler: Handler, got: (ByteArray) -> Unit): Sheet {
            this@CameraPhotoTest.got = got
            return unseen(size, handler)
        }

        override fun unseen(size: VideoSize, handler: Handler): Sheet {
            sizes += size
            val surface = Surface(SurfaceTexture(0))
            sheets += surface
            return Sheet(surface) { closed += surface }
        }
    }

    private val said = mutableListOf<String>()
    private val shots = mutableListOf<Shot>()
    private val target = Surface(SurfaceTexture(0))
    private val lens = Lens("0", false, LensKind.Main, 1f, VideoSize.STEPS, "0", most = 800)
    private lateinit var eye: CameraEye

    @Before
    fun make() {
        val app = RuntimeEnvironment.getApplication()
        val map = StreamConfigurationMapBuilder.newBuilder().apply {
            for ((w, h) in listOf(4000 to 3000, 4000 to 2252, 1920 to 1080)) addOutputSize(JPEG, Size(w, h))
            for ((w, h) in listOf(1920 to 1080, 640 to 480, 176 to 144)) addOutputSize(ImageFormat.YUV_420_888, Size(w, h))
        }.build()
        val manager = shadowOf(app.getSystemService(Context.CAMERA_SERVICE) as CameraManager)
        for (id in listOf("0", "4")) {
            val facts = ShadowCameraCharacteristics.newCameraCharacteristics()
            shadowOf(facts).set(CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE, Rect(0, 0, 4000, 3000))
            shadowOf(facts).set(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP, map)
            shadowOf(facts).set(
                CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES,
                intArrayOf(CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_VIDEO, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE),
            )
            manager.addCamera(id, facts)
        }
        eye = CameraEye(app, Handler(Looper.getMainLooper()), object : Eye.Events {
            override fun opened() = add("opened")
            override fun taken() = add("taken")
            override fun free() = add("free")
            override fun failed(error: String) = add(error)
            private fun add(what: String) {
                said += what
            }
        }, doors)
    }

    @After
    fun nothing_is_left() {
        eye.close()
        main.idle()
        assertEquals(sheets, closed)
        assertTrue("nothing is planned", main.isIdle)
    }

    private fun pass(millis: Long) = main.idleFor(Duration.ofMillis(millis))

    private fun open(fps: Int = 30, lens: Lens = this.lens, view: CameraView = CameraView()) {
        eye.open(lens, at(fps), view, target)
        main.idle()
    }

    private fun press(turn: Int = 1) {
        eye.photo(turn) { shots += it }
        main.idle()
    }

    private val now get() = sessions.last()

    /** One picture is through, with this light. */
    private fun seen(light: Int) {
        val result = ShadowTotalCaptureResult.newTotalCaptureResult()
        shadowOf(result).set(CaptureResult.CONTROL_AE_STATE, light)
        now.watches!!.onCaptureCompleted(now, now.repeating!!, result)
    }

    private val jpeg = byteArrayOf(1, 2, 3)

    /** After every photo: the video as before, on the same surface, and the camera was never opened anew. */
    private fun assertBack() {
        assertEquals(listOf(target), now.surfaces)
        assertTrue(now.repeating != null)
        assertEquals(listOf("opened"), said)
        assertEquals(sheets, closed)
    }

    @Test
    fun beside_the_video() {
        open(view = CameraView(200))
        press()
        assertEquals("promised by Android", 0, asked)
        assertEquals(listOf(VideoSize(4000, 3000), VideoSize(640, 480)), sizes)
        assertEquals(listOf(target, sheets[0]), now.surfaces)
        val photo = now
        repeat(5) { seen(CaptureResult.CONTROL_AE_STATE_SEARCHING) }
        assertEquals(null, photo.still)
        seen(CaptureResult.CONTROL_AE_STATE_CONVERGED)
        val still = photo.still!!
        assertEquals(90, still.get(CaptureRequest.JPEG_ORIENTATION))
        assertEquals("the part that is seen", Rect(1000, 750, 3000, 2250), still.get(CaptureRequest.SCALER_CROP_REGION))
        assertEquals(CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_VIDEO, still.get(CaptureRequest.CONTROL_AF_MODE))
        assertEquals(null, still.get(CaptureRequest.JPEG_GPS_LOCATION))
        assertEquals(0, shots.size)
        got!!(jpeg)
        assertEquals("the camera may still draw on them", 0, closed.size)
        main.idle()
        assertSame(jpeg, shots.single().jpeg)
        assertEquals("beside 4000x3000", shots.single().how)
        assertBack()
        pass(20_000)
        assertEquals(1, shots.size)
    }

    @Test
    fun without_a_promise_the_video_stands_still() {
        for (word in listOf(null, false)) {
            promises = word
            open(fps = 60)
            press()
            assertEquals(listOf(sheets[sheets.size - 1], sheets[sheets.size - 2]), now.surfaces)
            // Light and focus never come to rest.
            pass(900)
            assertEquals(null, now.still)
            pass(200)
            assertEquals(CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE, now.still!!.get(CaptureRequest.CONTROL_AF_MODE))
            got!!(jpeg)
            main.idle()
            assertEquals("alone 4000x3000", shots.last().how)
            assertBack()
            eye.close()
            said.clear()
        }
        assertEquals(2, asked)
        promises = true
        open(fps = 60)
        press()
        assertEquals(target, now.surfaces.first())
    }

    @Test
    fun a_lens_behind_another_takes_its_own_photo() {
        promises = true
        open(lens = lens.copy(camera = "0", behind = "4", most = 100))
        press()
        assertEquals(1, asked)
        val of = OutputConfiguration::class.java.getDeclaredField("mPhysicalCameraId").apply { isAccessible = true }
        assertEquals(listOf("4", "4"), now.outputs.map(of::get))
    }

    @Test
    fun refused_both_ways_the_video_goes_on() {
        open()
        answers += listOf(false, false)
        press()
        // The video, both ways, and the video again.
        assertEquals(4, sessions.size)
        assertEquals(null to "alone SESSION_REFUSED", shots.single().run { jpeg to how })
        assertBack()
        // Refused only beside it: then alone.
        answers += false
        press()
        pass(1_100)
        got!!(jpeg)
        main.idle()
        assertEquals("alone 4000x3000", shots.last().how)
        assertBack()
    }

    @Test
    fun a_camera_that_says_nothing_or_gives_nothing() {
        open()
        press()
        pass(5_900)
        assertEquals(0, shots.size)
        pass(200)
        assertEquals(null to "beside LATE", shots.single().run { jpeg to how })
        assertBack()
        // A late one is nobody's.
        got!!(jpeg)
        answers += null
        press()
        pass(6_100)
        assertEquals(2, shots.size)
        assertBack()
    }

    @Test
    fun the_video_does_not_come_back() {
        open()
        press()
        pass(1_100)
        answers += null
        got!!(jpeg)
        pass(2_900)
        assertEquals(listOf("opened"), said)
        pass(200)
        // The photo is there all the same, and then the camera has failed: it is opened anew by the one who asked for it.
        assertSame(jpeg, shots.single().jpeg)
        assertEquals(listOf("opened", "NO_SESSION"), said)
        said.clear()
        open()
        press()
        pass(1_100)
        answers += false
        got!!(jpeg)
        main.idle()
        assertEquals(listOf("opened", "SESSION_REFUSED"), said)
        assertEquals(2, shots.size)
    }

    @Test
    fun another_surface_another_part_or_the_end_meanwhile() {
        eye.photo(1) { shots += it }
        assertEquals("no camera", null, shots.single().jpeg)
        eye.open(lens, at(30), CameraView(), target)
        // Still opening: it waits.
        press()
        assertEquals(2, now.surfaces.size)
        eye.look(CameraView(400))
        pass(1_100)
        got!!(jpeg)
        main.idle()
        assertEquals(Rect(1500, 1125, 2500, 1875), now.repeating!!.get(CaptureRequest.SCALER_CROP_REGION))
        assertEquals(2, shots.size)
        press()
        val other = Surface(SurfaceTexture(0))
        eye.switch(other, CameraView()) { said += "switched" }
        main.idle()
        assertEquals(null, shots[2].jpeg)
        assertEquals(listOf(other), now.surfaces)
        press()
        eye.close()
        assertEquals(4, shots.size)
        got!!(jpeg)
        pass(10_000)
        assertEquals(4, shots.size)
        assertEquals(listOf("opened", "switched"), said)
    }
}
