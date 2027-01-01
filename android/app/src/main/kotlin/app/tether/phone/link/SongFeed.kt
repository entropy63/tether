package app.tether.phone.link

import android.graphics.BitmapFactory
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import app.tether.phone.data.PcStore
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** What a device plays. See docs/song.md. */
data class Song(
    val title: String,
    val artist: String = "",
    /** The app that plays it, if it is known. */
    val app: String = "",
    val playing: Boolean = false,
    /** Where it was when this was told; `null` when the player does not say. */
    val positionMs: Long? = null,
    /** `null` for a radio station and whatever else has no end. */
    val lengthMs: Long? = null,
    /** Percent. */
    val speed: Int = 100,
    val next: Boolean = false,
    val previous: Boolean = false,
    /** Which picture it has. */
    val picture: String? = null,
) {
    /** Where it is [ms] after this was told. */
    fun after(ms: Long): Long? = positionMs?.let { from ->
        val now = from + if (playing) ms.coerceAtLeast(0) * speed / 100 else 0
        lengthMs?.let { now.coerceAtMost(it) } ?: now
    }

    /** As the shared core reads it. */
    fun toJson(): JsonObject = buildJsonObject {
        put("title", title)
        put("artist", artist)
        put("app", app)
        put("playing", playing)
        positionMs?.let { put("position_ms", it) }
        lengthMs?.let { put("length_ms", it) }
        put("speed", speed)
        put("next", next)
        put("previous", previous)
        picture?.let { put("picture", it) }
    }

    /** What somebody listens to is in no log, not even by mistake. */
    override fun toString() = "Song"
}

/** [rev] only says which news this is; `null`: nothing plays that has a name. */
data class SongNow(val rev: Long, val song: Song?)

/** The connection the song is asked for on. Every call blocks. */
interface SongPort {
    fun open(): Answer<Long>
    fun wait(handle: Long, secs: Int, seen: Long): Answer<SongNow?>

    /** A JPEG, or nothing. */
    fun picture(handle: Long, id: String): ByteArray

    /** Shut the connection, even under a [wait]. */
    fun cut(handle: Long)
}

class LinkSongPort(
    private val link: Link,
    private val store: PcStore,
    private val network: Network,
    private val localNetworkAllowed: () -> Boolean,
) : SongPort {
    override fun open(): Answer<Long> {
        val record = store.record()
        val identity = store.identity()
        if (record == null || identity == null || store.forgotten) return Answer.Error(LinkCode.NotPaired)
        if (!localNetworkAllowed() || !network.online()) return Answer.Error(LinkCode.Unreachable)
        return when (val opened = Answers.open(link.open(identity, record))) {
            is Answer.Ok -> Answer.Ok(opened.value.handle)
            is Answer.Error -> opened
        }
    }

    override fun wait(handle: Long, secs: Int, seen: Long) = Answers.song(link.songWait(handle, secs, seen))

    override fun picture(handle: Long, id: String) = link.songPicture(handle, id)

    override fun cut(handle: Long) = link.cut(handle)
}

/** A song as Home shows it. */
data class SongUi(
    val song: Song,
    /** When the PC told of it, by this phone's clock. */
    val at: Long,
    /** `null` while it is on its way, and for a song without one. */
    val picture: ImageBitmap? = null,
)

/**
 * What the PC plays, for as long as Home is on the screen: from [start] to [stop] it holds
 * a connection of its own and asks to be told of each change. Nothing before or after, and
 * nothing of it is kept.
 */
class SongFeed(
    private val port: SongPort,
    private val clock: () -> Long,
    private val pauses: LongArray = longArrayOf(1_000, 2_000, 5_000),
    /** The least time between two asks. */
    private val gapMs: Long = 100,
    private val decode: (ByteArray) -> ImageBitmap? = ::coverOf,
) {
    private val _ui = MutableStateFlow<SongUi?>(null)
    val ui: StateFlow<SongUi?> = _ui.asStateFlow()

    @Volatile private var stopped = false
    @Volatile private var held: Long? = null
    private val wake = Semaphore(0)
    private var started = false

    @Synchronized
    fun start() {
        if (started || stopped) return
        started = true
        thread(name = "tether-song", isDaemon = true) { work() }
    }

    /** For good: the next look at Home makes a new feed. */
    fun stop() {
        stopped = true
        wake.release()
        held?.let { runCatching { port.cut(it) } }
    }

    private fun work() {
        // The last few, so that going back a track asks for nothing. Only this thread uses it.
        val pictures = LinkedHashMap<String, ImageBitmap>()
        var seen = 0L
        var failures = 0

        fun drop() {
            held?.let { runCatching { port.cut(it) } }
            held = null
        }

        fun failed() {
            drop()
            // One lost connection is not worth a blink. After two, what it plays is not known.
            if (failures > 0) _ui.value = null
            wake.tryAcquire(pauses[failures.coerceAtMost(pauses.lastIndex)], TimeUnit.MILLISECONDS)
            failures++
        }

        fun show(on: Long, now: SongNow) {
            seen = now.rev
            val song = now.song
            val id = song?.picture
            val shown = song?.let { SongUi(it, clock(), id?.let(pictures::get)) }
            _ui.value = shown
            if (shown == null || id == null || shown.picture != null || stopped) return
            // The title does not wait for it.
            val picture = port.picture(on, id).takeIf { it.isNotEmpty() }?.let(decode) ?: return
            pictures[id] = picture
            while (pictures.size > KEPT) pictures.remove(pictures.keys.first())
            _ui.value = shown.copy(picture = picture)
        }

        while (!stopped) {
            try {
                val on = held ?: when (val opened = port.open()) {
                    is Answer.Ok -> opened.value.also {
                        // Before the next look at `stopped`, so that [stop] either cuts this or is seen.
                        held = it
                        // A new connection: ask for what plays, whatever it is.
                        seen = 0
                    }
                    is Answer.Error -> {
                        failed()
                        continue
                    }
                }
                if (stopped) break
                when (val answer = port.wait(on, WAIT_SECONDS, seen)) {
                    is Answer.Ok -> {
                        failures = 0
                        answer.value?.let { show(on, it) }
                        wake.tryAcquire(gapMs, TimeUnit.MILLISECONDS)
                    }
                    is Answer.Error -> if (!stopped) failed()
                }
            } catch (e: InterruptedException) {
                break
            } catch (e: Exception) {
                // Never crash the app over one round.
                runCatching { failed() }
            }
        }
        drop()
        _ui.value = null
    }

    private companion object {
        /** Short, as docs/song.md asks: the PC listens to its players only while asked. */
        const val WAIT_SECONDS = 10

        /** Pictures, of 1.6 MB each once decoded. */
        const val KEPT = 3
    }
}

/** The picture of a song as the PC sends it: a JPEG no larger than agreed, or nothing. */
fun coverOf(jpeg: ByteArray): ImageBitmap? {
    val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(jpeg, 0, jpeg.size, size)
    if (size.outMimeType != "image/jpeg" || size.outWidth !in 1..COVER_SIDE || size.outHeight !in 1..COVER_SIDE) return null
    return BitmapFactory.decodeByteArray(jpeg, 0, jpeg.size)?.asImageBitmap()
}

private const val COVER_SIDE = 640
