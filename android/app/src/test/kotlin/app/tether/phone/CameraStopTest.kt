package app.tether.phone

import android.Manifest
import android.content.Intent
import android.graphics.SurfaceTexture
import android.os.Looper
import android.view.Surface
import app.tether.phone.camera.CameraDesk
import app.tether.phone.camera.CameraHooks
import app.tether.phone.camera.CameraRecord
import app.tether.phone.camera.CameraRunner
import app.tether.phone.camera.CameraService
import app.tether.phone.camera.CameraState
import app.tether.phone.camera.Lens
import app.tether.phone.camera.LensKind
import app.tether.phone.camera.Lenses
import app.tether.phone.camera.Notice
import app.tether.phone.camera.PrefsCameraMemory
import app.tether.phone.camera.VideoSize
import app.tether.phone.clip.BootReceiver
import app.tether.phone.find.PcWait
import app.tether.phone.link.Answer
import app.tether.phone.link.CameraCall
import app.tether.phone.link.CameraNo
import app.tether.phone.link.PcState
import app.tether.phone.ui.StopWords
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import java.io.File
import java.time.Duration
import java.util.concurrent.atomic.AtomicInteger

/** "Stop Tether in the background" and the PC's camera: it ends with the rest, and waits for the same button. */
@RunWith(RobolectricTestRunner::class)
class CameraStopTest {
    @get:Rule val folder = TemporaryFolder()
    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private val main = shadowOf(Looper.getMainLooper())
    private val line = FakeLine()
    private val port = FakeCameraPort().apply { answers.add(Answer.Ok(line)) }
    private val eye = FakeEye()
    private val encoder = FakeEncoder(Surface(SurfaceTexture(0)))
    private val body = FakeBody()
    private val starts = AtomicInteger()

    /** As the app's own, but with a camera that is none. */
    private val hooks by lazy {
        CameraHooks(
            app,
            runner = { hooks ->
                val front = Lens("1", true, LensKind.Front, 1f, VideoSize.STEPS, "1", sensor = 270)
                CameraRunner(
                    port, CameraDesk({ Lenses(listOf(front)) }, { false }, PrefsCameraMemory(app)),
                    CameraRecord(File(folder.root, "record.txt")),
                    eye = { _, events -> eye.also { it.events = events } },
                    encoder = { _, events -> encoder.also { it.events = events } },
                    body = { _, events -> body.also { it.events = events } },
                    show = hooks::show, forget = hooks::forget, cannotHold = hooks::cannotHold, looper = Looper.getMainLooper(),
                    microphone = { error("none") },
                )
            },
            startService = { starts.incrementAndGet() > 0 },
            pc = { PcState(camera = true) },
        )
    }

    @Before
    fun allow() = shadowOf(app).grantPermissions(Manifest.permission.CAMERA)

    @After
    fun end() {
        app.settings.setStopped(false)
        hooks.setOn(false)
        main.idleFor(Duration.ofSeconds(6))
    }

    private fun until(what: () -> Boolean) {
        val end = System.currentTimeMillis() + 10_000
        while (true) {
            main.idle()
            if (what()) return
            check(System.currentTimeMillis() < end) { "not reached" }
            Thread.sleep(5)
        }
    }

    private fun stopped(on: Boolean) {
        app.settings.setStopped(on)
        hooks.switchChanged()
    }

    private fun live() {
        hooks.setOn(true)
        hooks.serviceStarted(ears = false)
        hooks.told(hooks.pressed())
        hooks.called(CameraCall(7, "1"))
        until { line.got.isNotEmpty() }
        encoder.give(key = true)
        until { hooks.state.value.on && body.awake && eye.open }
    }

    @Test
    fun a_call_that_runs_ends_at_once() {
        live()
        stopped(true)
        main.idle()
        assertFalse("Android's green dot goes with it", eye.open)
        assertFalse(encoder.running || body.awake || body.feels)
        assertEquals("nothing on Home", CameraState(), hooks.state.value)
        // The app on the PC hears why, and no connection is left.
        until { line.got.lastOrNull()?.kind == 5 && line.closed }
        assertEquals(CameraNo.Off.byte, line.got.last().data.single().toInt().toChar())
        assertFalse(app.pcWait.holds(PcWait.User.Camera))
        // A call that was on its way.
        hooks.called(CameraCall(8, "1"))
        main.idle()
        assertFalse(eye.open)
    }

    /** Turned on again it is ready as before, and takes nobody's place: that only the switch itself does. */
    @Test
    fun turned_on_again_it_is_as_before() {
        live()
        stopped(true)
        assertTrue(app.settings.prefs.value.cameraSwitch)
        assertFalse(hooks.switchedOn)
        assertEquals("the switch was not pressed", 0L, hooks.pressed())
        val before = starts.get()
        stopped(false)
        assertEquals(before + 1, starts.get())
        hooks.serviceStarted(ears = false)
        until { hooks.state.value.notice == Notice.Ready }
        assertEquals(0L, hooks.pressed())
        assertTrue(hooks.ready()!!.on)
        assertTrue(app.pcWait.holds(PcWait.User.Camera))
    }

    @Test
    fun a_switch_pressed_meanwhile_waits() {
        stopped(true)
        hooks.setOn(true)
        assertFalse(hooks.switchedOn)
        assertEquals(0, starts.get())
        assertFalse(app.pcWait.held)
        stopped(false)
        assertEquals(1, starts.get())
        assertTrue("now this is the camera", hooks.pressed() != 0L)
        // Switched off, and stopped before the PC has heard of it: the moment for that is over too.
        hooks.serviceStarted(ears = false)
        hooks.setOn(false)
        assertTrue(app.pcWait.holds(PcWait.User.Camera))
        stopped(true)
        assertFalse(app.pcWait.held)
    }

    @Test
    fun the_app_stops_its_own_and_nothing_starts_it() {
        app.settings.setSync(false)
        app.camera.setOn(true)
        shadowOf(app).clearStartedServices()
        app.setStopped(true)
        fun started() = generateSequence { shadowOf(app).nextStartedService }
            .any { it.component?.className == CameraService::class.java.name }
        BootReceiver().onReceive(app, Intent(Intent.ACTION_BOOT_COMPLETED))
        app.camera.appShown()
        main.idle()
        assertFalse(started())
        assertNull(shadowOf(app).nextStartedActivity)
        app.setStopped(false)
        assertTrue(started())
        app.camera.setOn(false)
    }

    @Test
    fun the_question_names_the_camera_only_while_its_switch_is_on() {
        assertTrue("files from the PC, the PC camera, and pausing" in StopWords.loss(downloads = false, camera = true))
        assertFalse("camera" in StopWords.loss(downloads = true, camera = false))
        assertTrue(
            "the notice of a finished download, the PC camera, and" in StopWords.loss(downloads = true, camera = true),
        )
    }
}
