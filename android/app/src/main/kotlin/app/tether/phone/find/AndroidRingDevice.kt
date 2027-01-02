package app.tether.phone.find

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaPlayer
import android.media.RingtoneManager
import android.media.ToneGenerator
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import androidx.core.content.edit
import app.tether.phone.R
import app.tether.phone.ui.ThisDevice

class PrefsRingMemory(context: Context) : RingMemory {
    private val prefs = context.getSharedPreferences("find", Context.MODE_PRIVATE)

    override fun seen(pc: String) = prefs.getLong(SEEN + pc, 0)

    override fun setSeen(pc: String, number: Long) =
        prefs.edit { if (number == 0L && pc.isNotEmpty()) remove(SEEN + pc) else putLong(SEEN + pc, number) }

    override var previousVolume: Int?
        get() = prefs.getInt(VOLUME, -1).takeIf { it >= 0 }
        set(value) = prefs.edit { if (value == null) remove(VOLUME) else putInt(VOLUME, value) }

    private companion object {
        const val SEEN = "seen"
        const val VOLUME = "volume"
    }
}

/**
 * The alarm stream, the vibrator and the ringing screen. From the background, Android 17
 * allows the sound and the volume because Tether holds the exact alarm permission, these
 * are alarm sounds, and the sync service is running.
 */
class AndroidRingDevice(context: Context) : RingDevice {
    private val app = context.applicationContext
    private val audio = app.getSystemService(AudioManager::class.java)
    private val notifications = app.getSystemService(NotificationManager::class.java)
    private val main = Handler(Looper.getMainLooper())

    private val alarm = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_ALARM)
        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
        .build()
    private val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
        .setAudioAttributes(alarm)
        .build()

    private var sounding = false
    private var player: MediaPlayer? = null
    private var tone: ToneGenerator? = null
    private var awake: PowerManager.WakeLock? = null

    override fun volume(): Int = audio.getStreamVolume(AudioManager.STREAM_ALARM)

    override fun maxVolume(): Int = audio.getStreamMaxVolume(AudioManager.STREAM_ALARM)

    override fun setVolume(level: Int) {
        // Do Not Disturb set to total silence refuses this.
        runCatching { audio.setStreamVolume(AudioManager.STREAM_ALARM, level, 0) }
    }

    override fun startSound() {
        if (sounding) return
        sounding = true
        // Only while ringing, and never longer: the minute has to be counted with the screen off.
        awake = app.getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "tether:ringing")
            .apply { acquire(Ringer.RING_FOR_MS + 5_000) }
        runCatching { audio.requestAudioFocus(focus) }
        player = play()
        if (player == null) {
            // No sound of the phone's own can be played: a plain tone is better than silence.
            tone = runCatching {
                ToneGenerator(AudioManager.STREAM_ALARM, ToneGenerator.MAX_VOLUME)
                    .apply { startTone(ToneGenerator.TONE_CDMA_EMERGENCY_RINGBACK) }
            }.getOrNull()
        }
        vibrate()
    }

    private fun play(): MediaPlayer? {
        val kinds = listOf(RingtoneManager.TYPE_ALARM, RingtoneManager.TYPE_RINGTONE, RingtoneManager.TYPE_NOTIFICATION)
        for (kind in kinds) {
            val sound = RingtoneManager.getDefaultUri(kind) ?: continue
            val player = MediaPlayer()
            val started = runCatching {
                player.setAudioAttributes(alarm)
                player.setDataSource(app, sound)
                player.isLooping = true
                player.prepare()
                player.start()
            }
            if (started.isSuccess) return player
            player.release()
        }
        return null
    }

    private fun vibrator(): Vibrator = app.getSystemService(VibratorManager::class.java).defaultVibrator

    private fun vibrate() {
        val pattern = VibrationEffect.createWaveform(longArrayOf(0, 800, 600), 0)
        runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                vibrator().vibrate(pattern, VibrationAttributes.createForUsage(VibrationAttributes.USAGE_ALARM))
            } else {
                @Suppress("DEPRECATION")
                vibrator().vibrate(pattern, alarm)
            }
        }
    }

    override fun stopSound() {
        if (!sounding) return
        sounding = false
        runCatching { player?.stop() }
        player?.release()
        player = null
        runCatching {
            tone?.stopTone()
            tone?.release()
        }
        tone = null
        runCatching { vibrator().cancel() }
        runCatching { audio.abandonAudioFocusRequest(focus) }
        awake?.takeIf { it.isHeld }?.release()
        awake = null
    }

    override fun announce() {
        // Without notifications allowed the screen still comes up, and the other way round.
        runCatching { notify(notification()) }
        // Allowed from the background by "appear on top".
        runCatching { app.startActivity(RingActivity.intent(app)) }
    }

    // Without the permission the call does nothing, which is all that can be done.
    @SuppressLint("MissingPermission", "NotificationPermission")
    private fun notify(notification: Notification) = notifications.notify(NOTICE_ID, notification)

    private fun notification(): Notification {
        notifications.createNotificationChannel(
            NotificationChannel(
                CHANNEL,
                app.getString(R.string.find_channel),
                NotificationManager.IMPORTANCE_HIGH,
            ).apply {
                // The ringing is the alarm stream's; the notification itself is silent.
                setSound(null, null)
                enableVibration(false)
                lockscreenVisibility = Notification.VISIBILITY_PUBLIC
            },
        )
        val open = screen(RingActivity.intent(app), 1)
        val stop = screen(RingActivity.stopIntent(app), 2)
        return Notification.Builder(app, CHANNEL)
            .setSmallIcon(R.drawable.ic_ring)
            .setContentTitle(app.getString(R.string.find_title, ThisDevice.word))
            .setContentText(app.getString(R.string.find_text))
            .setCategory(Notification.CATEGORY_ALARM)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setOngoing(true)
            .setContentIntent(open)
            .setFullScreenIntent(open, true)
            // Through the screen, where Android lets the volume be put back.
            .addAction(
                Notification.Action.Builder(
                    Icon.createWithResource(app, R.drawable.ic_close),
                    app.getString(R.string.find_stop),
                    stop,
                ).build(),
            )
            .build()
    }

    private fun screen(intent: Intent, code: Int) =
        PendingIntent.getActivity(app, code, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)

    override fun dismiss() = notifications.cancel(NOTICE_ID)

    override fun after(millis: Long, block: () -> Unit): () -> Unit {
        val run = Runnable(block)
        main.postDelayed(run, millis)
        return { main.removeCallbacks(run) }
    }

    companion object {
        private const val CHANNEL = "find"
        const val NOTICE_ID = 48
    }
}
