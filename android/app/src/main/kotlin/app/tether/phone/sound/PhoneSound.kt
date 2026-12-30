package app.tether.phone.sound

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioManager
import android.media.AudioPlaybackConfiguration
import android.os.BatteryManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.KeyEvent
import app.tether.phone.link.Song

/**
 * What the PC is told: the media volume in percent, whether something plays, and the
 * battery, which travels with it. No names, unless the person lets the PC show the [song].
 */
data class PhoneMedia(
    val volume: Int,
    val muted: Boolean,
    val playing: Boolean,
    /** In percent; `null` if the phone does not say. */
    val battery: Int? = null,
    val charging: Boolean = false,
    /** Only of a [SongDevice]. */
    val song: Song? = null,
)

/** Everything the PC can ask of the phone's sound. The list is fixed. */
sealed interface MediaAction {
    data object PlayPause : MediaAction
    data object Next : MediaAction
    data object Previous : MediaAction
    data class SetVolume(val percent: Int) : MediaAction
    data class SetMuted(val muted: Boolean) : MediaAction
    /** The picture of the song, for the PC's small window. No key is pressed. */
    data object SongPicture : MediaAction
}

/** The phone's media sound. */
interface SoundDevice {
    fun read(): PhoneMedia
    fun apply(action: MediaAction)

    /** Call [changed] whenever something in [read] may have, until [stopWatching]. */
    fun watch(changed: () -> Unit)
    fun stopWatching()
}

/**
 * Needs no permission of its own. On Android 17 a volume change from the background is
 * ignored unless the app runs a foreground service (sync's) and may set exact alarms
 * (already declared, for "Find my phone"). Media keys have no such limit.
 */
class AndroidSoundDevice(private val context: Context) : SoundDevice {
    private val audio = context.getSystemService(AudioManager::class.java)
    private var receiver: BroadcastReceiver? = null
    private var playback: AudioManager.AudioPlaybackCallback? = null

    private val lowest get() = audio.getStreamMinVolume(STREAM)
    private val range get() = (audio.getStreamMaxVolume(STREAM) - lowest).coerceAtLeast(1)

    override fun read(): PhoneMedia {
        // The last word of the system on the battery; asking costs nothing.
        val power = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        val level = power?.getIntExtra(BatteryManager.EXTRA_LEVEL, -1) ?: -1
        val scale = power?.getIntExtra(BatteryManager.EXTRA_SCALE, -1) ?: -1
        val status = power?.getIntExtra(BatteryManager.EXTRA_STATUS, -1) ?: -1
        return PhoneMedia(
            volume = (((audio.getStreamVolume(STREAM) - lowest) * 100 + range / 2) / range).coerceIn(0, 100),
            muted = audio.isStreamMute(STREAM),
            playing = audio.isMusicActive,
            battery = if (level >= 0 && scale > 0) (level * 100 / scale).coerceIn(0, 100) else null,
            charging = status == BatteryManager.BATTERY_STATUS_CHARGING || status == BatteryManager.BATTERY_STATUS_FULL,
        )
    }

    override fun apply(action: MediaAction) {
        // A phone may refuse (a volume limit, Do Not Disturb): that must not end the link.
        runCatching {
            when (action) {
                MediaAction.PlayPause -> press(KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE)
                MediaAction.Next -> press(KeyEvent.KEYCODE_MEDIA_NEXT)
                MediaAction.Previous -> press(KeyEvent.KEYCODE_MEDIA_PREVIOUS)
                MediaAction.SongPicture -> Unit
                is MediaAction.SetVolume ->
                    audio.setStreamVolume(STREAM, lowest + (action.percent.coerceIn(0, 100) * range + 50) / 100, 0)
                is MediaAction.SetMuted -> audio.adjustStreamVolume(
                    STREAM, if (action.muted) AudioManager.ADJUST_MUTE else AudioManager.ADJUST_UNMUTE, 0,
                )
            }
        }
    }

    private fun press(key: Int) {
        val now = SystemClock.uptimeMillis()
        audio.dispatchMediaKeyEvent(KeyEvent(now, now, KeyEvent.ACTION_DOWN, key, 0))
        audio.dispatchMediaKeyEvent(KeyEvent(now, now, KeyEvent.ACTION_UP, key, 0))
    }

    @Synchronized
    override fun watch(changed: () -> Unit) {
        if (receiver != null) return
        val heard = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) = changed()
        }
        // The system says these to whoever is listening; they are not in the public API.
        val filter = IntentFilter().apply {
            addAction("android.media.VOLUME_CHANGED_ACTION")
            addAction("android.media.STREAM_MUTE_CHANGED_ACTION")
            // Comes often; only a new percentage or charging state is sent on.
            addAction(Intent.ACTION_BATTERY_CHANGED)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            context.registerReceiver(heard, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            context.registerReceiver(heard, filter)
        }
        receiver = heard
        playback = object : AudioManager.AudioPlaybackCallback() {
            override fun onPlaybackConfigChanged(configs: MutableList<AudioPlaybackConfiguration>?) = changed()
        }.also { audio.registerAudioPlaybackCallback(it, Handler(Looper.getMainLooper())) }
    }

    @Synchronized
    override fun stopWatching() {
        receiver?.let { runCatching { context.unregisterReceiver(it) } }
        receiver = null
        playback?.let { audio.unregisterAudioPlaybackCallback(it) }
        playback = null
    }

    private companion object {
        const val STREAM = AudioManager.STREAM_MUSIC
    }
}
