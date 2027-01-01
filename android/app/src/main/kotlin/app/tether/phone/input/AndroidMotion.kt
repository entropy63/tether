package app.tether.phone.input

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.media.AudioManager
import android.view.Surface

/** What the air mouse needs of the phone. */
class AirTools(val motion: Motion, val calls: Calls)

/** The gyroscope, and which way is down. Told on the main thread. */
class AndroidMotion(
    context: Context,
    /** How often it reads, as `SensorManager.registerListener` has it. */
    private val rate: Int = SensorManager.SENSOR_DELAY_GAME,
    /** How the screen is turned, as `Display.getRotation` has it. */
    private val rotation: () -> Int,
) : Motion, SensorEventListener {
    private val sensors = context.getSystemService(SensorManager::class.java)
    private val gyroscope = sensors?.getDefaultSensor(Sensor.TYPE_GYROSCOPE)
    /** A phone without a sensor for gravity alone has it in this one, with every shake. */
    private val down = sensors?.getDefaultSensor(Sensor.TYPE_GRAVITY)
        ?: sensors?.getDefaultSensor(Sensor.TYPE_ACCELEROMETER)

    private var turned: ((FloatArray, FloatArray, Long) -> Unit)? = null
    private var turn = Surface.ROTATION_0
    private var gravity: FloatArray? = null

    override val there = gyroscope != null && down != null

    override fun start(turned: (rates: FloatArray, gravity: FloatArray, nanos: Long) -> Unit): Boolean {
        if (!there) return false
        this.turned = turned
        gravity = null
        turn = rotation()
        if (sensors.registerListener(this, down, rate) && sensors.registerListener(this, gyroscope, rate)) return true
        stop()
        return false
    }

    override fun screenTurned() {
        turn = rotation()
    }

    override fun stop() {
        sensors?.unregisterListener(this)
        turned = null
    }

    override fun onSensorChanged(event: SensorEvent) {
        if (event.sensor.type == Sensor.TYPE_GYROSCOPE) {
            val gravity = gravity ?: return
            turned?.invoke(onScreen(event.values, turn), onScreen(gravity, turn), event.timestamp)
            return
        }
        val before = gravity
        gravity = if (before == null || event.sensor.type == Sensor.TYPE_GRAVITY) event.values.copyOf(3)
        else FloatArray(3) { before[it] + (event.values[it] - before[it]) * EVENED }
    }

    override fun onAccuracyChanged(sensor: Sensor, accuracy: Int) = Unit

    companion object {
        /** How much of a new reading counts, where shakes are in it. */
        private const val EVENED = 0.1f

        /** From the phone's axes to those of its screen, which may be turned. */
        fun onScreen(of: FloatArray, rotation: Int): FloatArray = when (rotation) {
            Surface.ROTATION_90 -> floatArrayOf(-of[1], of[0], of[2])
            Surface.ROTATION_180 -> floatArrayOf(-of[0], -of[1], of[2])
            Surface.ROTATION_270 -> floatArrayOf(of[1], -of[0], of[2])
            else -> floatArrayOf(of[0], of[1], of[2])
        }
    }
}

/** Phone calls, as far as the phone's sound tells: that needs no permission. */
interface Calls {
    /** It rings, or someone is talking. */
    val now: Boolean

    /** [began] when a call comes; what it returns ends the watching. */
    fun watch(began: () -> Unit): () -> Unit
}

class AndroidCalls(private val context: Context) : Calls {
    private val audio = context.getSystemService(AudioManager::class.java)

    override val now get() = audio.mode != AudioManager.MODE_NORMAL

    override fun watch(began: () -> Unit): () -> Unit {
        val listener = AudioManager.OnModeChangedListener { if (it != AudioManager.MODE_NORMAL) began() }
        audio.addOnModeChangedListener(context.mainExecutor, listener)
        return { audio.removeOnModeChangedListener(listener) }
    }
}
