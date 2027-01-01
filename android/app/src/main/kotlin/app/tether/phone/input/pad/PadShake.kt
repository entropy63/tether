package app.tether.phone.input.pad

import android.content.Context
import android.media.AudioAttributes
import android.os.Build
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager

/** The phone's vibration. */
interface Shaker {
    /** It can be told how strongly. */
    val scales: Boolean

    /** For [PadShake.LONG] milliseconds, in place of what goes on; [strength] is 1 to 255. */
    fun shake(strength: Int)
    fun stop()
}

/**
 * The game's rumble on the phone. Always for a moment only and renewed while the game goes on,
 * so that a "stop" that is lost ends by itself.
 */
class PadShake(private val shaker: Shaker, private val clock: Clock = Clock { System.nanoTime() }) : PadRumble {
    @Volatile var on = true

    /** Read by the page: a tick of its own would end the rumble. */
    @Volatile var shaking = false
        private set
    private var now = 0
    private var since = 0L

    override fun ask(large: Int, small: Int) {
        val asked = maxOf(large, small / 2)
        val strength = when {
            !on -> 0
            shaker.scales -> asked
            else -> if (asked >= ON_FROM) WHOLE else 0
        }
        val at = clock.now()
        if (strength == 0) {
            if (now == 0) return
            now = 0
            shaking = false
            return shaker.stop()
        }
        // A game may change it with every picture: not each of those is worth a call to Android.
        val due = if (strength == now) RENEWED else if (now == 0) 0 else CHANGED
        if (now != 0 && at - since < due * MILLIS) return
        now = strength
        since = at
        shaking = true
        shaker.shake(strength)
    }

    companion object {
        /** Milliseconds of one shake, after how many it is renewed, and between two strengths at least. */
        const val LONG = 1_000L
        const val RENEWED = 700L
        const val CHANGED = 40L
        /** A phone that knows no strengths shakes from here on. */
        const val ON_FROM = 40
        private const val WHOLE = 255
        private const val MILLIS = 1_000_000L
    }
}

class AndroidShaker(context: Context) : Shaker {
    private val vibrator: Vibrator? = context.getSystemService(VibratorManager::class.java)?.defaultVibrator
    override val scales = vibrator?.hasAmplitudeControl() == true

    override fun shake(strength: Int) {
        val vibrator = vibrator ?: return
        val effect = VibrationEffect.createOneShot(
            PadShake.LONG, if (scales) strength.coerceIn(1, 255) else VibrationEffect.DEFAULT_AMPLITUDE,
        )
        // As the sound of a game, and not as that of a key.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            vibrator.vibrate(effect, VibrationAttributes.createForUsage(VibrationAttributes.USAGE_MEDIA))
        } else {
            val game = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_GAME).build()
            @Suppress("DEPRECATION")
            vibrator.vibrate(effect, game)
        }
    }

    override fun stop() {
        vibrator?.cancel()
    }
}
