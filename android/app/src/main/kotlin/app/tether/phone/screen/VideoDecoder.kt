package app.tether.phone.screen

import android.media.MediaCodec
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import android.view.Surface

/**
 * H.264 pictures onto a surface, each shown as soon as it is decoded. The surface
 * comes and goes with the screen; after it comes back, decoding starts again from
 * the next key picture.
 *
 * A decoder that fails, or draws nothing for [PATIENCE_MS], gets a second chance from a new key
 * picture, then the careful one of [Codecs] gets one, and then the viewer is told. Each failure is
 * in Android's log under [TAG].
 */
class VideoDecoder(private val codecs: Codecs = AndroidCodecs) : PictureSink {
    private class Waiting(val data: ByteArray, val offset: Int, val key: Boolean)

    private val lock = Any()
    private var viewer: PictureSink.Viewer? = null
    private var surface: Surface? = null
    private var codec: Codec? = null
    /** What the codec in use calls; one of an earlier codec is not listened to. */
    private var ear: Codecs.Heard? = null
    private var width = 0
    private var height = 0

    /** Input buffers the codec has free, and pictures waiting for one. */
    private val free = ArrayDeque<Int>()
    private val waiting = ArrayDeque<Waiting>()

    private var failures = 0
    private var careful = false
    /** The careful one has drawn: the next viewing begins with it. */
    private var carefulDraws = false
    /** Since when this codec draws; 0: it has not yet. */
    private var drawsSince = 0L
    private var startedAt = 0L

    private val clock = Handler(Looper.getMainLooper())
    private var watched = false
    private val nothingDrawn = Runnable {
        synchronized(lock) {
            if (!watched) return@Runnable
            watched = false
            if (viewer?.watching != true) return@Runnable
            if (surface == null) giveUp("there was nowhere to draw for ${PATIENCE_MS / 1000} s")
            else failed("nothing drawn in ${PATIENCE_MS / 1000} s", null)
        }
    }

    override fun begin(viewer: PictureSink.Viewer) {
        synchronized(lock) {
            this.viewer = viewer
            careful = carefulDraws
            failures = 0
            unwatch()
        }
    }

    fun show(on: Surface?) {
        synchronized(lock) {
            if (surface === on) return
            stop()
            unwatch()
            surface = on
        }
    }

    /** A surface went away; another may already have taken its place. */
    fun lose(on: Surface) {
        synchronized(lock) {
            if (surface !== on) return
            stop()
            unwatch()
            surface = null
        }
    }

    override fun sizes(width: Int, height: Int) {
        synchronized(lock) {
            if (width == this.width && height == this.height) return
            stop()
            unwatch()
            this.width = width
            this.height = height
        }
    }

    override fun picture(data: ByteArray, offset: Int, key: Boolean): Boolean {
        synchronized(lock) {
            if (!watched && drawsSince == 0L) {
                watched = true
                clock.postDelayed(nothingDrawn, PATIENCE_MS)
            }
            // Nothing to draw on: the picture is not wanted, and not missed.
            val on = surface ?: return true
            if (codec == null) {
                if (!key || width == 0 || !start(on)) return false
            }
            // Too far behind to catch up: start over from a key picture.
            if (waiting.size > MOST_WAITING) {
                stop()
                return false
            }
            waiting.addLast(Waiting(data, offset, key))
            return feed()
        }
    }

    private fun start(on: Surface): Boolean {
        val own = Ear()
        ear = own
        startedAt = SystemClock.elapsedRealtime()
        return try {
            codec = codecs.open(careful, width, height, on, own)
            Log.i(TAG, "${codec?.name} starts: ${width}x$height${if (careful) ", careful" else ""}")
            true
        } catch (e: Exception) {
            failed("no start", e)
            false
        }
    }

    private inner class Ear : Codecs.Heard {
        override fun room(index: Int) = mine {
            free.addLast(index)
            feed()
        }

        override fun decoded(index: Int, picture: Boolean) = mine {
            runCatching { codec?.done(index, draw = picture) }
                .onFailure { return@mine failed("a picture could not be drawn", it) }
            if (picture && drawsSince == 0L) {
                drawsSince = SystemClock.elapsedRealtime()
                carefulDraws = careful
                unwatch()
                Log.i(TAG, "${codec?.name} draws, after ${drawsSince - startedAt} ms")
            }
        }

        override fun error(why: Throwable) = mine { failed("it stopped", why) }

        private inline fun mine(act: () -> Unit) {
            synchronized(lock) { if (ear === this && codec != null) act() }
        }
    }

    /** Called with [lock] held. False when the codec failed and was dropped. */
    private fun feed(): Boolean {
        val current = codec ?: return false
        return try {
            while (free.isNotEmpty() && waiting.isNotEmpty()) {
                val next = waiting.removeFirst()
                current.give(free.removeFirst(), next.data, next.offset, next.key)
            }
            true
        } catch (e: Exception) {
            failed("a picture could not be given to it", e)
            false
        }
    }

    /** Called with [lock] held. */
    private fun failed(what: String, why: Throwable?) {
        val name = codec?.name ?: "decoder"
        stop()
        unwatch()
        failures++
        val said = "$name, ${width}x$height, failure $failures: $what${why?.let { ": ${words(it)}" }.orEmpty()}"
        if (failures > 2) return giveUp(said)
        Log.w(TAG, said)
        if (failures == 2) careful = true
        viewer?.needsKey()
    }

    private fun giveUp(why: String) {
        Log.w(TAG, "given up: $why")
        stop()
        carefulDraws = false
        viewer?.cannotShow()
    }

    private fun words(why: Throwable): String = generateSequence(why) { it.cause }.take(3).joinToString(" < ") {
        val more = (it as? MediaCodec.CodecException)?.let { e -> " ${e.errorCode} ${e.diagnosticInfo}" }.orEmpty()
        "${it.javaClass.simpleName}$more ${it.message.orEmpty()}"
    }

    private fun unwatch() {
        watched = false
        clock.removeCallbacks(nothingDrawn)
    }

    /** Called with [lock] held. */
    private fun stop() {
        // After a good while the next failure is another one, and not the same once more.
        if (drawsSince != 0L && SystemClock.elapsedRealtime() - drawsSince > GOOD_MS) failures = 0
        ear = null
        codec?.stop()
        codec = null
        drawsSince = 0
        free.clear()
        waiting.clear()
    }

    fun release() = show(null)

    private companion object {
        const val TAG = "TetherScreen"
        const val MOST_WAITING = 30
        const val PATIENCE_MS = 8_000L
        /** Has it drawn for as long, it was a decoder that works. */
        const val GOOD_MS = 30_000L
    }
}
