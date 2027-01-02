package app.tether.phone

import android.Manifest
import android.app.Notification
import android.app.NotificationManager
import android.content.Intent
import android.os.Looper
import app.tether.phone.camera.CameraHooks
import app.tether.phone.camera.CameraNotices
import app.tether.phone.camera.CameraReceiver
import app.tether.phone.camera.CameraService
import app.tether.phone.camera.CameraState
import app.tether.phone.camera.CameraTapActivity
import app.tether.phone.camera.Heat
import app.tether.phone.camera.Notice
import app.tether.phone.camera.PrefsCameraMemory
import app.tether.phone.camera.Video
import app.tether.phone.camera.VideoSize
import app.tether.phone.clip.BootReceiver
import app.tether.phone.clip.Notices
import app.tether.phone.data.CameraLocked
import app.tether.phone.data.Settings
import app.tether.phone.find.AndroidRingDevice
import app.tether.phone.find.PcWait
import app.tether.phone.link.CameraCall
import app.tether.phone.link.CameraReady
import app.tether.phone.link.PcState
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowSettings
import java.time.Duration
import java.util.concurrent.CopyOnWriteArrayList

/** The switch, the service that holds the right to the camera, and the notices. No camera is opened. */
@RunWith(RobolectricTestRunner::class)
class CameraServiceTest {
    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private val manager = shadowOf(app.getSystemService(NotificationManager::class.java))
    private val main = shadowOf(Looper.getMainLooper())
    private val hooks: CameraHooks get() = app.camera

    @Before
    fun allow() = shadowOf(app).grantPermissions(Manifest.permission.CAMERA)

    @After
    fun off() {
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

    private fun service() = Robolectric.buildService(CameraService::class.java, Intent()).create()
    /** The next start of the camera's service; the one for sync is not meant. */
    private fun started(): Intent? = generateSequence { shadowOf(app).nextStartedService }
        .firstOrNull { it.component?.className == CameraService::class.java.name }
    private fun tap(): Notification? = manager.getNotification(CameraNotices.TAP_ID)
    private fun Notification.title() = extras.getString(Notification.EXTRA_TITLE)
    private fun Notification.text() = extras.getString(Notification.EXTRA_TEXT)

    @Test
    fun the_switch_starts_the_service_and_the_wait() {
        hooks.setOn(true)
        assertEquals(CameraService::class.java.name, started()!!.component!!.className)
        val service = service().startCommand(0, 1).get()
        assertEquals(CameraNotices.SERVICE_ID, shadowOf(service).lastForegroundNotificationId)
        until { hooks.state.value.notice == Notice.Ready }
        assertTrue(app.pcWait.holds(PcWait.User.Camera))
        assertEquals(ready(true, 0), hooks.ready())
    }

    @Test
    fun switched_off_the_pc_is_still_told_and_then_nothing_waits() {
        hooks.setOn(true)
        val service = service().startCommand(0, 1)
        hooks.told(hooks.pressed())
        hooks.setOn(false)
        assertEquals(ready(false, 0), hooks.ready())
        assertTrue(hooks.pressed() > 0)
        assertTrue(app.pcWait.holds(PcWait.User.Camera))
        service.destroy()
        hooks.told(hooks.pressed())
        main.idle()
        assertFalse(app.pcWait.held)
        // A PC that knows nothing of a camera hears nothing of one any more.
        assertNull(hooks.ready())
        assertEquals(CameraState(), hooks.state.value)
        assertNull(tap())
    }

    @Test
    fun a_pc_that_cannot_be_told_does_not_keep_it_waiting() {
        hooks.setOn(true)
        service().startCommand(0, 1)
        hooks.setOn(false)
        main.idleFor(Duration.ofSeconds(6))
        assertFalse(app.pcWait.held)
        // It is told when something else waits again.
        assertTrue(hooks.pressed() > 0)
    }

    @Test
    fun asked_too_often_nothing_changes() {
        hooks.setOn(true)
        service().startCommand(0, 1)
        val press = hooks.pressed()
        hooks.switchChanged()
        assertEquals(press, hooks.pressed())
        hooks.setOn(false)
        val off = hooks.pressed()
        assertTrue(off > press)
        hooks.switchChanged()
        assertEquals(off, hooks.pressed())
    }

    @Test
    fun without_the_permission_it_asks_for_a_tap() {
        shadowOf(app).denyPermissions(Manifest.permission.CAMERA)
        hooks.setOn(true)
        assertNull(started())
        until { tap() != null }
        assertEquals("PC camera needs a tap", tap()!!.title())
        assertFalse(app.pcWait.held)
    }

    @Test
    fun started_again_by_android_it_goes_on() {
        app.settings.setCamera(true)
        val service = Robolectric.buildService(CameraService::class.java, null).create()
        assertEquals(android.app.Service.START_STICKY, service.get().onStartCommand(null, 0, 1))
        until { hooks.state.value.notice == Notice.Ready }
    }

    @Test
    fun a_service_without_the_switch_ends() {
        val service = service().startCommand(0, 1).get()
        assertTrue(shadowOf(service).isStoppedBySelf)
        assertFalse(app.pcWait.held)
    }

    @Test
    fun the_service_gone_a_call_asks_for_a_tap() {
        hooks.setOn(true)
        service().startCommand(0, 1).destroy()
        until { tap()?.title() == "PC camera needs a tap" }
        hooks.called(CameraCall(7))
        until { tap()?.title() == "Your PC wants the camera" }
        assertEquals("Tap to turn it on.", tap()!!.text())
        assertEquals(
            CameraTapActivity::class.java.name,
            shadowOf(tap()!!.contentIntent).savedIntent.component!!.className,
        )
        assertNull(tap()!!.fullScreenIntent)
        // Not named again over the wait.
        assertEquals(ready(true, 7), hooks.ready())
        hooks.called(CameraCall(0))
        until { tap()?.title() == "PC camera needs a tap" }
    }

    @Test
    fun opening_tether_makes_it_ready_again() {
        app.settings.setCamera(true)
        hooks.appShown()
        assertNotNull(started())
        service().startCommand(0, 1)
        until { hooks.state.value.notice == Notice.Ready }
        while (started() != null) Unit
        hooks.appShown()
        assertNull("it runs already", started())
    }

    @Test
    fun at_boot_with_the_switch_off_nothing_begins() {
        BootReceiver().onReceive(app, Intent(Intent.ACTION_BOOT_COMPLETED))
        main.idleFor(Duration.ofSeconds(4))
        assertNull(tap())
        assertNull(shadowOf(app).nextStartedActivity)
        assertFalse(app.pcWait.held)
    }

    @Test
    fun at_boot_the_screen_comes_first() {
        app.settings.setCamera(true)
        ShadowSettings.setCanDrawOverlays(true)
        BootReceiver().onReceive(app, Intent(Intent.ACTION_BOOT_COMPLETED))
        main.idle()
        assertEquals(CameraTapActivity::class.java.name, shadowOf(app).nextStartedActivity.component!!.className)
        assertNull(started())
        assertNull(tap())
        // The screen stayed dark, and that window never came.
        main.idleFor(Duration.ofSeconds(4))
        until { tap() != null }
    }

    @Test
    fun at_boot_without_appear_on_top_a_notice() {
        app.settings.setCamera(true)
        ShadowSettings.setCanDrawOverlays(false)
        BootReceiver().onReceive(app, Intent(Intent.ACTION_BOOT_COMPLETED))
        until { tap() != null }
        assertEquals("Tap to make it ready again.", tap()!!.text())
    }

    @Test
    fun the_tap_starts_the_service_and_goes() {
        app.settings.setCamera(true)
        val window = Robolectric.buildActivity(CameraTapActivity::class.java).setup().get()
        assertEquals(CameraService::class.java.name, started()!!.component!!.className)
        assertFalse(window.isFinishing)
        main.idleFor(Duration.ofSeconds(2))
        assertTrue(window.isFinishing)
    }

    @Test
    fun what_the_notice_says() {
        val notices = CameraNotices(app)
        fun says(state: CameraState) = notices.notice(state).let { n ->
            Triple(n.title(), n.text(), n.actions?.map { it.title.toString() }.orEmpty())
        }
        assertEquals(Triple("PC camera is ready", "Your PC can turn on this phone’s camera.", emptyList<String>()), says(CameraState(Notice.Ready)))
        assertEquals(Triple("PC camera is on", null, listOf("Stop", "Flip")), says(CameraState(Notice.On)))
        assertEquals(
            Triple("PC camera is on", "Warm: 540p", listOf("Stop", "Flip")),
            says(CameraState(Notice.On, Heat.Warm, Video(VideoSize(960, 540), 30, 1))),
        )
        assertEquals("Hot: fewer pictures", says(CameraState(Notice.On, Heat.Hot)).second)
        assertEquals(
            Triple("Camera and microphone are on", null, listOf("Stop", "Flip")), says(CameraState(Notice.On, sound = true)),
        )
        assertEquals(Triple("PC camera is on", "Reconnecting to the PC", listOf("Stop")), says(CameraState(Notice.Reconnecting)))
        assertEquals(emptyList<String>(), says(CameraState(Notice.Stopped)).third)
        assertEquals(listOf("Stop"), says(CameraState(Notice.Busy)).third)
        assertEquals("It comes back when the phone is cooler.", says(CameraState(Notice.Hot)).second)
        val on = notices.notice(CameraState(Notice.On))
        assertEquals(Notification.VISIBILITY_PUBLIC, on.visibility)
        assertTrue(on.flags and Notification.FLAG_ONGOING_EVENT != 0)
        assertEquals(
            listOf(CameraReceiver.STOP, CameraReceiver.FLIP),
            on.actions.map { shadowOf(it.actionIntent).savedIntent.action },
        )
        assertTrue(on.actions.none { it.isAuthenticationRequired })
    }

    @Test
    fun the_numbers_of_all_notices_differ() {
        val all = listOf(
            Notices.SERVICE_ID, Notices.RESUME_ID, Notices.OFF_ID, Notices.FILE_ID, Notices.RETURNED_ID,
            Notices.DOWNLOADS_ID, AndroidRingDevice.NOTICE_ID,
            CameraNotices.SERVICE_ID, CameraNotices.TAP_ID, CameraNotices.SIGN_ID,
        )
        assertEquals(all.size, all.toSet().size)
    }

    @Test
    fun a_lens_that_did_not_do_sixty_is_kept_until_android_is_another() {
        assertEquals(emptySet<String>(), PrefsCameraMemory(app, "one").slow)
        PrefsCameraMemory(app, "one").addSlow("0")
        PrefsCameraMemory(app, "one").addSlow("2")
        assertEquals(setOf("0", "2"), PrefsCameraMemory(app, "one").slow)
        assertEquals(emptySet<String>(), PrefsCameraMemory(app, "two").slow)
        PrefsCameraMemory(app, "two").addSlow("1")
        assertEquals(setOf("1"), PrefsCameraMemory(app, "two").slow)
    }

    /** Of the PC's side nothing is there but what it said last. */
    private fun hooks(camera: Boolean?, tell: (Boolean) -> Boolean) =
        CameraHooks(app, startService = { true }, tellSide = { tell }, pc = { PcState(camera = camera) })

    @Test
    fun the_side_is_told_and_then_it_is_the_pcs() {
        val told = CopyOnWriteArrayList<Boolean>()
        val mine = hooks(true) { told.add(it) }
        mine.setFront(false)
        assertEquals(false, mine.front.value)
        until { mine.side() == null }
        assertEquals(listOf(false), told.toList())
        assertEquals("until its state says so", false, mine.front.value)
        // Planned on the thread that told it, a moment after that.
        until {
            main.idleFor(Duration.ofSeconds(11))
            mine.front.value == null
        }
    }

    @Test
    fun the_side_waits_for_a_pc_that_cannot_be_reached() {
        val tried = CopyOnWriteArrayList<Boolean>()
        val mine = hooks(true) { !tried.add(it) }
        mine.setFront(false)
        until { tried.size == 1 }
        main.idleFor(Duration.ofSeconds(60))
        assertEquals(false, mine.side())
        // Also after the app was started anew.
        val later = hooks(true) { true }
        assertEquals(false to false, later.side() to later.front.value)
        // The wait has told it. One chosen meanwhile stays.
        later.sideTold(true)
        assertEquals(false, later.side())
        later.sideTold(false)
        assertNull(later.side())
    }

    @Test
    fun an_older_pc_is_told_no_side() {
        val tried = CopyOnWriteArrayList<Boolean>()
        hooks(null) { tried.add(it) }.setFront(false)
        Thread.sleep(50)
        assertTrue(tried.isEmpty())
    }

    @Test
    fun use_this_phone_is_the_switch_once_more() {
        hooks.setOn(true)
        hooks.told(hooks.pressed())
        hooks.called(CameraCall(7))
        assertEquals(ready(true, 7), hooks.ready())
        hooks.choose()
        assertTrue(hooks.pressed() != 0L)
        assertEquals("a call that stands is heard again", ready(true, 0), hooks.ready())
    }

    @Test
    fun the_choices_are_kept_and_off_at_first() {
        val first = app.settings.prefs.value
        assertFalse(first.camera || first.cameraLight || first.cameraVibrate)
        assertEquals(CameraLocked.TurnOn, first.cameraLocked)
        hooks.setLocked(CameraLocked.Ask)
        hooks.setLight(true)
        hooks.setVibrate(true)
        val kept = Settings(app).prefs.value
        assertEquals(app.settings.prefs.value, kept)
        assertTrue(kept.cameraLight && kept.cameraVibrate)
        assertEquals(CameraLocked.Ask, kept.cameraLocked)
    }

    private fun ready(on: Boolean, seen: Long, sound: Boolean = false) =
        CameraReady(on, seen, photo = true, times = true, sound = sound, mute = !sound)

    // The microphone.

    private fun allowMicrophone() = shadowOf(app).grantPermissions(Manifest.permission.RECORD_AUDIO)

    private fun types(service: CameraService) = service.foregroundServiceType

    @Test
    fun the_service_has_the_microphone_only_when_wanted_and_allowed() {
        hooks.setOn(true)
        val service = service().startCommand(0, 1)
        assertEquals(CAMERA, types(service.get()))
        // Wanted, and not allowed: Android would end Tether for that.
        hooks.setSound(true)
        assertNotNull("once more", started())
        service.startCommand(0, 2)
        assertEquals(CAMERA, types(service.get()))
        assertEquals(ready(true, 0), hooks.ready())
        allowMicrophone()
        assertEquals(ready(true, 0, sound = true), hooks.ready())
        service.startCommand(0, 3)
        assertEquals(CAMERA or MICROPHONE, types(service.get()))
        hooks.setSound(false)
        service.startCommand(0, 4)
        assertEquals(CAMERA, types(service.get()))
        assertEquals(ready(true, 0), hooks.ready())
    }

    @Test
    fun a_microphone_that_android_refuses_does_not_cost_the_camera() {
        val asked = mutableListOf<Int>()
        fun got(mayHear: Boolean, vararg allowed: Int): Int {
            asked.clear()
            return CameraService.typesGot(mayHear) { asked.add(it); it in allowed }
        }
        assertEquals(CAMERA or MICROPHONE, got(true, CAMERA, CAMERA or MICROPHONE))
        assertEquals("only once", 1, asked.size)
        assertEquals(CAMERA, got(true, CAMERA))
        assertEquals(CAMERA, got(false, CAMERA, CAMERA or MICROPHONE))
        assertEquals("never named", listOf(CAMERA), asked)
        assertEquals(0, got(true))
    }

    /** As the camera: the permission may come or go in Android's settings while Tether is not on the screen. */
    @Test
    fun opening_tether_sees_what_was_allowed_meanwhile() {
        app.settings.setCameraSound(true)
        hooks.setOn(true)
        val service = service().startCommand(0, 1)
        until { hooks.state.value.notice == Notice.Ready }
        generateSequence { started() }.count()
        hooks.appShown()
        assertNull("nothing is new", started())
        allowMicrophone()
        hooks.appShown()
        assertNotNull(started())
        service.startCommand(0, 2)
        assertEquals(CAMERA or MICROPHONE, types(service.get()))
        hooks.appShown()
        assertNull(started())
        shadowOf(app).denyPermissions(Manifest.permission.RECORD_AUDIO)
        hooks.appShown()
        assertNotNull(started())
        service.startCommand(0, 3)
        assertEquals(CAMERA, types(service.get()))
    }

    @Test
    fun switched_off_the_choice_is_only_kept() {
        assertFalse(app.settings.prefs.value.cameraSound)
        generateSequence { started() }.count()
        hooks.setSound(true)
        assertNull(started())
        assertTrue(Settings(app).prefs.value.cameraSound)
        assertFalse(app.pcWait.held)
    }

    private companion object {
        const val CAMERA = android.content.pm.ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA
        const val MICROPHONE = android.content.pm.ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
    }
}
