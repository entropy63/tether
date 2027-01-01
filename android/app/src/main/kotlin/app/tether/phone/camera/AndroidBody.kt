package app.tether.phone.camera

import android.app.KeyguardManager
import android.content.Context
import android.content.Intent
import android.hardware.SensorManager
import android.media.AudioAttributes
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.PowerManager
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.VibratorManager
import android.provider.Settings
import android.view.OrientationEventListener
import app.tether.phone.data.Prefs

class AndroidBody(
    context: Context,
    private val handler: Handler,
    private val events: CameraBody.Events,
    private val prefs: () -> Prefs,
) : CameraBody {
    private val app = context.applicationContext
    private val power = app.getSystemService(PowerManager::class.java)

    // Limited, so that nothing that goes wrong here holds the phone awake for a night.
    private val awake = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "tether:camera").apply { setReferenceCounted(false) }
    private val wifi = (app.getSystemService(Context.WIFI_SERVICE) as WifiManager)
        .createWifiLock(WifiManager.WIFI_MODE_FULL_LOW_LATENCY, "tether:camera").apply { setReferenceCounted(false) }
    private val renew = object : Runnable {
        override fun run() {
            awake.acquire(AWAKE_MS)
            handler.postDelayed(this, AWAKE_MS / 2)
        }
    }

    @Volatile private var quarter = 0
    private val turning = object : OrientationEventListener(app, SensorManager.SENSOR_DELAY_NORMAL) {
        override fun onOrientationChanged(degrees: Int) {
            val now = deviceQuarter(degrees, quarter)
            if (now == quarter) return
            quarter = now
            events.turned(now)
        }
    }
    private val warming = PowerManager.OnThermalStatusChangedListener { status ->
        handler.post { if (feeling) events.heat(heatOf(status)) }
    }
    private var feeling = false

    override fun awake(on: Boolean) {
        handler.removeCallbacks(renew)
        if (on) {
            renew.run()
            runCatching { wifi.acquire() }
            turning.enable()
        } else {
            runCatching { turning.disable() }
            runCatching { if (wifi.isHeld) wifi.release() }
            if (awake.isHeld) awake.release()
        }
    }

    override fun feelHeat(on: Boolean) {
        if (on == feeling) return
        feeling = on
        // A device that does not tell of its heat is no reason for no picture.
        runCatching { if (on) power.addThermalStatusListener(warming) else power.removeThermalStatusListener(warming) }
    }

    override fun heat() = heatOf(power.currentThermalStatus)

    override fun quarter() = quarter

    override fun locked() = app.getSystemService(KeyguardManager::class.java).isKeyguardLocked

    override fun sign() {
        if (prefs().cameraVibrate) vibrate()
        if (!prefs().cameraLight || power.isInteractive) return
        // "Appear on top" allows it from the background.
        if (Settings.canDrawOverlays(app)) {
            app.startActivity(Intent(app, CameraSignActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } else {
            CameraNotices(app).sign()
        }
    }

    private fun vibrate() {
        val vibrator = app.getSystemService(VibratorManager::class.java).defaultVibrator
        val once = VibrationEffect.createOneShot(VIBRATE_MS, VibrationEffect.DEFAULT_AMPLITUDE)
        runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                vibrator.vibrate(once, VibrationAttributes.createForUsage(VibrationAttributes.USAGE_NOTIFICATION))
            } else {
                @Suppress("DEPRECATION")
                vibrator.vibrate(once, AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_NOTIFICATION).build())
            }
        }
    }

    private companion object {
        const val AWAKE_MS = 10 * 60_000L
        const val VIBRATE_MS = 150L
    }
}
