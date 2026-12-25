package app.tether.phone.screen

import android.media.MediaCodec
import android.media.MediaFormat
import android.os.Handler
import android.os.HandlerThread
import android.view.Surface

/**
 * H.264 pictures onto a surface, each shown as soon as it is decoded. The surface
 * comes and goes with the screen; after it comes back, decoding starts again from
 * the next key picture.
 */
class VideoDecoder : PictureSink {
    private class Waiting(val data: ByteArray, val offset: Int, val key: Boolean)

    private val lock = Any()
    private var surface: Surface? = null
    private var codec: MediaCodec? = null
    private var thread: HandlerThread? = null
    private var width = 0
    private var height = 0

    /** Input buffers the codec has free, and pictures waiting for one. */
    private val free = ArrayDeque<Int>()
    private val waiting = ArrayDeque<Waiting>()

    fun show(on: Surface?) {
        synchronized(lock) {
            if (surface === on) return
            stop()
            surface = on
        }
    }

    /** A surface went away; another may already have taken its place. */
    fun lose(on: Surface) {
        synchronized(lock) {
            if (surface !== on) return
            stop()
            surface = null
        }
    }

    override fun sizes(width: Int, height: Int) {
        synchronized(lock) {
            if (width == this.width && height == this.height) return
            stop()
            this.width = width
            this.height = height
        }
    }

    override fun picture(data: ByteArray, offset: Int, key: Boolean): Boolean {
        synchronized(lock) {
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

    private fun start(on: Surface): Boolean = runCatching {
        val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height).apply {
            setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
            setInteger(MediaFormat.KEY_PRIORITY, 0)
            setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, maxOf(width * height, 1 shl 20))
        }
        val own = HandlerThread("tether-video").apply { start() }
        thread = own
        val made = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
        codec = made
        made.setCallback(callback, Handler(own.looper))
        made.configure(format, on, null, 0)
        made.start()
    }.onFailure { stop() }.isSuccess

    private val callback = object : MediaCodec.Callback() {
        override fun onInputBufferAvailable(from: MediaCodec, index: Int) {
            synchronized(lock) {
                if (from !== codec) return
                free.addLast(index)
                feed()
            }
        }

        override fun onOutputBufferAvailable(from: MediaCodec, index: Int, info: MediaCodec.BufferInfo) {
            synchronized(lock) {
                if (from !== codec) return
                runCatching { from.releaseOutputBuffer(index, info.size > 0) }
            }
        }

        override fun onError(from: MediaCodec, e: MediaCodec.CodecException) {
            synchronized(lock) { if (from === codec) stop() }
        }

        override fun onOutputFormatChanged(from: MediaCodec, format: MediaFormat) = Unit
    }

    /** Called with [lock] held. False when the codec failed and was dropped. */
    private fun feed(): Boolean {
        val current = codec ?: return false
        return runCatching {
            while (free.isNotEmpty() && waiting.isNotEmpty()) {
                val index = free.removeFirst()
                val next = waiting.removeFirst()
                val buffer = current.getInputBuffer(index)!!
                val size = next.data.size - next.offset
                buffer.clear()
                buffer.put(next.data, next.offset, size)
                val flags = if (next.key) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0
                current.queueInputBuffer(index, 0, size, System.nanoTime() / 1000, flags)
            }
        }.onFailure { stop() }.isSuccess
    }

    /** Called with [lock] held. */
    private fun stop() {
        codec?.let { runCatching { it.stop() }; runCatching { it.release() } }
        codec = null
        thread?.quitSafely()
        thread = null
        free.clear()
        waiting.clear()
    }

    fun release() = show(null)

    private companion object {
        const val MOST_WAITING = 30
    }
}
