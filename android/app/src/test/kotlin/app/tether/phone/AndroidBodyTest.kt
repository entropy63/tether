package app.tether.phone

import android.app.NotificationManager
import android.content.Context
import android.net.wifi.WifiManager
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.VibratorManager
import app.tether.phone.camera.AndroidBody
import app.tether.phone.camera.CameraBody
import app.tether.phone.camera.CameraNotices
import app.tether.phone.camera.CameraSignActivity
import app.tether.phone.camera.Heat
import app.tether.phone.data.Prefs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowPowerManager
import org.robolectric.shadows.ShadowSettings
import java.time.Duration
import java.util.concurrent.CopyOnWriteArrayList

/** What keeps the phone awake, and the signs. */
@RunWith(RobolectricTestRunner::class)
class AndroidBodyTest {
    private val app get() = RuntimeEnvironment.getApplication()
    private val power get() = app.getSystemService(PowerManager::class.java)
    private val heats = CopyOnWriteArrayList<Heat>()
    private var prefs = Prefs()
    private val body by lazy {
        AndroidBody(
            app, Handler(Looper.getMainLooper()),
            object : CameraBody.Events {
                override fun turned(quarter: Int) = Unit
                override fun heat(now: Heat) {
                    heats.add(now)
                }
            },
        ) { prefs }
    }
    private val main = shadowOf(Looper.getMainLooper())
    private val vibrator get() = shadowOf(app.getSystemService(VibratorManager::class.java).defaultVibrator)
    private val sign get() = shadowOf(app.getSystemService(NotificationManager::class.java)).getNotification(CameraNotices.SIGN_ID)

    @Test
    fun awake_for_hours_if_need_be_and_not_a_moment_longer() {
        body.awake(true)
        val lock = ShadowPowerManager.getLatestWakeLock()
        assertTrue(lock.isHeld)
        main.idleFor(Duration.ofHours(2))
        assertTrue(lock.isHeld)
        assertEquals(1, shadowOf(app.getSystemService(Context.WIFI_SERVICE) as WifiManager).activeLockCount)
        body.awake(false)
        assertFalse(lock.isHeld)
        assertEquals(0, shadowOf(app.getSystemService(Context.WIFI_SERVICE) as WifiManager).activeLockCount)
        assertTrue("nothing is planned", main.isIdle)
        // Once more does no harm.
        body.awake(false)
    }

    @Test
    fun heat_is_heard_only_when_asked_for() {
        shadowOf(power).setCurrentThermalStatus(PowerManager.THERMAL_STATUS_MODERATE)
        main.idle()
        assertTrue(heats.isEmpty())
        assertEquals(Heat.Warm, body.heat())
        body.feelHeat(true)
        shadowOf(power).setCurrentThermalStatus(PowerManager.THERMAL_STATUS_SEVERE)
        main.idle()
        assertEquals(Heat.Hot, heats.last())
        body.feelHeat(false)
        val before = heats.size
        shadowOf(power).setCurrentThermalStatus(PowerManager.THERMAL_STATUS_NONE)
        main.idle()
        assertEquals(before, heats.size)
    }

    @Test
    fun at_first_there_is_no_sign() {
        shadowOf(power).turnScreenOn(false)
        body.sign()
        assertFalse(vibrator.isVibrating)
        assertNull(shadowOf(app).nextStartedActivity)
        assertNull(sign)
    }

    @Test
    fun it_vibrates_once() {
        prefs = Prefs(cameraVibrate = true)
        body.sign()
        assertTrue(vibrator.isVibrating)
        assertEquals(150L, vibrator.milliseconds)
        assertNull(shadowOf(app).nextStartedActivity)
    }

    @Test
    fun a_dark_screen_lights_up_and_one_that_is_on_stays_as_it_is() {
        prefs = Prefs(cameraLight = true)
        ShadowSettings.setCanDrawOverlays(true)
        body.sign()
        assertNull(shadowOf(app).nextStartedActivity)
        shadowOf(power).turnScreenOn(false)
        body.sign()
        assertEquals(CameraSignActivity::class.java.name, shadowOf(app).nextStartedActivity.component!!.className)
        assertNull(sign)
    }

    @Test
    fun without_appear_on_top_a_notice_lights_it() {
        prefs = Prefs(cameraLight = true)
        ShadowSettings.setCanDrawOverlays(false)
        shadowOf(power).turnScreenOn(false)
        body.sign()
        assertNull(shadowOf(app).nextStartedActivity)
        assertNotNull(sign.fullScreenIntent)
    }
}
