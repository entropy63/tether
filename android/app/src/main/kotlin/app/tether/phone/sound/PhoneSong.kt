package app.tether.phone.sound

import android.app.NotificationManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSession
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import android.service.notification.NotificationListenerService
import app.tether.phone.TetherApp
import app.tether.phone.link.Song
import java.io.ByteArrayOutputStream
import java.security.MessageDigest
import kotlin.math.abs
import kotlin.math.roundToInt

/** What this phone plays, for the small window at the PC's clock. See docs/song.md. */
interface SongDevice {
    /** As of now. `null`: nothing plays that has a name, or the person does not let it be told. */
    fun read(): Song?

    /** The JPEG of the song last [read]. */
    fun picture(): ByteArray?

    /**
     * Call [changed] whenever [read] may say something else. For one [owner]: another one
     * takes over, and only the last can stop it. Asked again, it looks whether it still may.
     */
    fun watch(owner: Any, changed: () -> Unit)
    fun stopWatching(owner: Any)
}

/** For a phone that tells nothing. */
object NoSong : SongDevice {
    override fun read(): Song? = null
    override fun picture(): ByteArray? = null
    override fun watch(owner: Any, changed: () -> Unit) {}
    override fun stopWatching(owner: Any) {}
}

/** Whether the PC cannot count from [old], told [ms] ago, to [now] by itself. */
internal fun isNews(old: Song?, ms: Long, now: Song?): Boolean {
    if (old == null || now == null) return old != now
    val there = old.after(ms)
    val here = now.positionMs
    val jumped = if (there == null || here == null) there != here else abs(there - here) > JUMP_MS
    return jumped || now.copy(positionMs = old.positionMs) != old
}

private const val JUMP_MS = 1_500L

/**
 * Android lets an app see what others play only if the person has turned it on under
 * "Notification access", which takes a service like this one. It is the smallest there can
 * be: it asks for no kind of notification (see the manifest), has no code that would take
 * one, and lets go as soon as Android has bound it. The permission stays without it.
 */
class SongListener : NotificationListenerService() {
    override fun onListenerConnected() {
        // The person has just turned it on, or the phone has started.
        (application as? TetherApp)?.takeIf { !it.settings.prefs.value.stopped }?.clipboard?.songChanged()
        runCatching { requestUnbind() }
    }

    companion object {
        fun name(context: Context) = ComponentName(context, SongListener::class.java)

        /** Whether the person has turned it on in Android's settings. */
        fun allowed(context: Context): Boolean = runCatching {
            context.getSystemService(NotificationManager::class.java).isNotificationListenerAccessGranted(name(context))
        }.getOrDefault(false)

        /** Android's own page for this, or the list it is in. */
        fun openSettings(context: Context) {
            val page = Intent(Settings.ACTION_NOTIFICATION_LISTENER_DETAIL_SETTINGS)
                .putExtra(Settings.EXTRA_NOTIFICATION_LISTENER_COMPONENT_NAME, name(context).flattenToString())
            val list = Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)
            listOf(page, list).any { runCatching { context.startActivity(it) }.isSuccess }
        }
    }
}

/** The phone's players, through Android's list of them. Nothing of it is written anywhere. */
class AndroidSongDevice(
    private val context: Context,
    /** The switch in settings. */
    private val wanted: () -> Boolean,
) : SongDevice {
    private val sessions by lazy { context.getSystemService(MediaSessionManager::class.java) }
    private val listener = SongListener.name(context)
    private val main = Handler(Looper.getMainLooper())

    private class Watch(val owner: Any, val changed: () -> Unit) {
        var list: MediaSessionManager.OnActiveSessionsChangedListener? = null
        val heard = mutableMapOf<MediaSession.Token, Pair<MediaController, MediaController.Callback>>()
    }

    // Two locks, so that Android's thread never waits for a picture to be made.
    private val watching = Any()
    private var watch: Watch? = null

    private val reading = Any()
    /** The words and the picture have to be read again. */
    @Volatile private var stale = true
    private var token: MediaSession.Token? = null
    private var named: Song? = null
    private var jpeg: ByteArray? = null

    private fun may() = wanted() && SongListener.allowed(context)

    /** The most important one first. Without the permission Android throws. */
    private fun players(): List<MediaController> =
        runCatching { sessions.getActiveSessions(listener) }.getOrNull().orEmpty()

    override fun read(): Song? = synchronized(reading) {
        val all = if (may()) players() else emptyList()
        val player = all.firstOrNull { it.playbackState.plays } ?: all.firstOrNull()
        if (player == null) {
            forget()
            return null
        }
        if (stale || player.sessionToken != token) {
            // First: a change that comes while this is read counts again.
            stale = false
            token = player.sessionToken
            val metadata = player.metadata
            jpeg = metadata?.art?.let(::jpegOf)
            named = metadata?.song?.copy(picture = jpeg?.let(::pictureId))
        }
        named?.at(player.playbackState, SystemClock.elapsedRealtime())
    }

    private fun forget() {
        stale = true
        token = null
        named = null
        jpeg = null
    }

    override fun picture(): ByteArray? = synchronized(reading) { jpeg.takeIf { may() } }

    override fun watch(owner: Any, changed: () -> Unit) {
        synchronized(watching) {
            if (!may()) return end()
            if (watch?.owner === owner) return
            end()
            val next = Watch(owner, changed)
            val list = MediaSessionManager.OnActiveSessionsChangedListener { now ->
                synchronized(watching) { if (watch === next) follow(next, now.orEmpty()) }
                // Also when the permission was taken away: then the list is empty.
                next.changed()
            }
            if (runCatching { sessions.addOnActiveSessionsChangedListener(list, listener, main) }.isFailure) return
            next.list = list
            watch = next
            stale = true
            follow(next, players())
        }
    }

    override fun stopWatching(owner: Any) {
        synchronized(watching) {
            if (watch?.owner !== owner) return
            end()
        }
        synchronized(reading) { forget() }
    }

    private fun end() {
        val old = watch ?: return
        watch = null
        old.list?.let { runCatching { sessions.removeOnActiveSessionsChangedListener(it) } }
        old.heard.values.forEach { (player, callback) -> runCatching { player.unregisterCallback(callback) } }
        old.heard.clear()
    }

    /** Listen to each of [now], as any of them may be the next to play. */
    private fun follow(mine: Watch, now: List<MediaController>) {
        val here = now.take(MOST_PLAYERS)
        val gone = mine.heard.keys - here.map { it.sessionToken }.toSet()
        gone.forEach { key -> mine.heard.remove(key)?.let { (player, heard) -> runCatching { player.unregisterCallback(heard) } } }
        here.filter { it.sessionToken !in mine.heard }.forEach { player ->
            val heard = object : MediaController.Callback() {
                private var last = player.playbackState

                override fun onPlaybackStateChanged(state: PlaybackState?) {
                    // Some players say every second where they are.
                    val news = moved(last, state)
                    last = state
                    if (news) mine.changed()
                }

                override fun onMetadataChanged(metadata: MediaMetadata?) {
                    stale = true
                    mine.changed()
                }
            }
            runCatching { player.registerCallback(heard, main) }.onSuccess { mine.heard[player.sessionToken] = player to heard }
        }
    }

    private companion object {
        const val MOST_PLAYERS = 8
    }
}

private val PlaybackState?.plays get() = this?.state == PlaybackState.STATE_PLAYING

private fun PlaybackState.can(action: Long) = actions and action != 0L

/** Where it is at [now], on the clock of [SystemClock.elapsedRealtime]. */
private fun PlaybackState.positionAt(now: Long): Long? {
    if (position < 0) return null
    val since = if (plays && lastPositionUpdateTime > 0) (now - lastPositionUpdateTime).coerceAtLeast(0) else 0
    return position + (since * playbackSpeed.coerceAtLeast(0f)).toLong()
}

/** Whether [new] says more than that time has gone by since [old]. */
internal fun moved(old: PlaybackState?, new: PlaybackState?): Boolean {
    if (old == null || new == null) return old != new
    if (old.state != new.state || old.playbackSpeed != new.playbackSpeed || old.actions != new.actions) return true
    val now = maxOf(old.lastPositionUpdateTime, new.lastPositionUpdateTime)
    val there = old.positionAt(now)
    val here = new.positionAt(now)
    return if (there == null || here == null) there != here else abs(there - here) > JUMP_MS
}

internal fun Song.at(state: PlaybackState?, now: Long): Song = copy(
    playing = state.plays,
    positionMs = state?.positionAt(now)?.let { at -> lengthMs?.let(at::coerceAtMost) ?: at },
    speed = state?.playbackSpeed?.takeIf { it > 0 }?.let { (it * 100).roundToInt().coerceIn(1, 1000) } ?: 100,
    next = state?.can(PlaybackState.ACTION_SKIP_TO_NEXT) == true,
    previous = state?.can(PlaybackState.ACTION_SKIP_TO_PREVIOUS) == true,
)

/** The words of it. The PC makes them fit to show; here they are only kept from being endless. */
internal val MediaMetadata.song: Song?
    get() {
        fun words(vararg keys: String) = keys.firstNotNullOfOrNull { key ->
            getText(key)?.takeIf { it.isNotBlank() }?.take(MOST_LETTERS)?.toString()?.dropLastWhile(Char::isHighSurrogate)
        }.orEmpty()
        val title = words(MediaMetadata.METADATA_KEY_TITLE, MediaMetadata.METADATA_KEY_DISPLAY_TITLE)
        val artist = words(
            MediaMetadata.METADATA_KEY_ARTIST, MediaMetadata.METADATA_KEY_ALBUM_ARTIST,
            MediaMetadata.METADATA_KEY_DISPLAY_SUBTITLE,
        )
        if (title.isEmpty() && artist.isEmpty()) return null
        return Song(title, artist, lengthMs = getLong(MediaMetadata.METADATA_KEY_DURATION).takeIf { it > 0 })
    }

/** Only a picture that is handed over with the song: an address of one is not followed. */
private val MediaMetadata.art: Bitmap?
    get() = getBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART)
        ?: getBitmap(MediaMetadata.METADATA_KEY_ART)
        ?: getBitmap(MediaMetadata.METADATA_KEY_DISPLAY_ICON)

/** A JPEG as docs/song.md wants it; `null` when that cannot be made. */
internal fun jpegOf(art: Bitmap): ByteArray? = runCatching {
    val longer = maxOf(art.width, art.height)
    val plain = if (art.config == Bitmap.Config.HARDWARE) art.copy(Bitmap.Config.ARGB_8888, false) else art
    val small = if (longer <= PICTURE_SIDE) plain else Bitmap.createScaledBitmap(
        plain,
        (art.width * PICTURE_SIDE / longer).coerceAtLeast(1), (art.height * PICTURE_SIDE / longer).coerceAtLeast(1), true,
    )
    listOf(85, 70, 55, 40, 25).firstNotNullOfOrNull { quality ->
        ByteArrayOutputStream().also { small.compress(Bitmap.CompressFormat.JPEG, quality, it) }.toByteArray()
            .takeIf { it.size in 4..PICTURE_BYTES }
    }
}.getOrNull()

/** The name of a picture, the same on both sides. */
internal fun pictureId(jpeg: ByteArray): String =
    MessageDigest.getInstance("SHA-256").digest(jpeg).take(8).joinToString("") { "%02x".format(null, it) }

private const val PICTURE_SIDE = 640
private const val PICTURE_BYTES = 100_000
private const val MOST_LETTERS = 400
