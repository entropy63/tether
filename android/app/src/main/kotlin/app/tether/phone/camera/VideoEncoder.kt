package app.tether.phone.camera

import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Bundle
import android.os.Handler
import android.os.SystemClock
import android.view.Surface
import java.nio.ByteBuffer

/** Makes H.264 of what is drawn on its surface. All of it on one thread, and its news too. */
interface Encoder {
    interface Events {
        /** [data] is only good during the call. [time]: when it was taken, in microseconds of [System.nanoTime]. */
        fun picture(key: Boolean, data: ByteBuffer, size: Int, time: Long)
        fun failed(error: String)
    }

    /** Ends what ran before. Throws what Android throws; see [errorName]. */
    fun start(video: Video): Surface
    fun wantKey()
    /** Takes no pictures meanwhile. */
    fun pause(on: Boolean)
    fun stop()
}

fun videoFormat(video: Video): MediaFormat =
    MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, video.size.width, video.size.height).apply {
        setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
        setInteger(MediaFormat.KEY_BIT_RATE, video.bitrate)
        setInteger(MediaFormat.KEY_BITRATE_MODE, MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_CBR)
        setInteger(MediaFormat.KEY_FRAME_RATE, video.fps)
        // Seconds between key pictures; one more whenever the PC asks for it.
        setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 5)
        setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
        setInteger(MediaFormat.KEY_LATENCY, 1)
        setInteger(MediaFormat.KEY_PRIORITY, 0)
        setInteger(MediaFormat.KEY_PREPEND_HEADER_TO_SYNC_FRAMES, 1)
        setInteger(MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT709)
        setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED)
        setInteger(MediaFormat.KEY_COLOR_TRANSFER, MediaFormat.COLOR_TRANSFER_SDR_VIDEO)
    }

/** For the record: a word of Android's, never of the person's. */
fun errorName(e: Throwable): String = (e as? MediaCodec.CodecException)?.diagnosticInfo ?: e.javaClass.simpleName

/** The phone's video encoders. Asking for them takes a moment, so it is done once. */
object VideoEncoders {
    private val all by lazy {
        runCatching {
            MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filter { info ->
                info.isEncoder && !info.isAlias && MediaFormat.MIMETYPE_VIDEO_AVC in info.supportedTypes
            }.sortedBy { if (it.isHardwareAccelerated) 0 else 1 }
        }.getOrDefault(emptyList())
    }

    /** The one for this size at so many pictures a second. */
    fun nameFor(size: VideoSize, fps: Int): String? = all.firstOrNull { info ->
        runCatching {
            info.getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_AVC).videoCapabilities
                ?.areSizeAndRateSupported(size.width, size.height, fps.toDouble())
        }.getOrNull() == true
    }?.name
}

class VideoEncoder(private val handler: Handler, private val events: Encoder.Events) : Encoder {
    private var codec: MediaCodec? = null
    private var surface: Surface? = null
    /** SPS and PPS, when the encoder does not put them in front of key pictures itself. */
    private var ownHeader = false
    private val stamps = Stamps()
    private var header: ByteArray = ByteArray(0)

    private val callback = object : MediaCodec.Callback() {
        override fun onInputBufferAvailable(codec: MediaCodec, index: Int) = Unit

        override fun onOutputBufferAvailable(codec: MediaCodec, index: Int, info: MediaCodec.BufferInfo) {
            if (codec !== this@VideoEncoder.codec) return
            try {
                val data = codec.getOutputBuffer(index)
                if (data != null && info.size > 0) {
                    data.position(info.offset).limit(info.offset + info.size)
                    take(data, info)
                }
            } catch (e: IllegalStateException) {
                events.failed(errorName(e))
            } finally {
                // It may have been ended by what was done with the picture.
                runCatching { codec.releaseOutputBuffer(index, false) }
            }
        }

        override fun onError(codec: MediaCodec, e: MediaCodec.CodecException) {
            if (codec === this@VideoEncoder.codec) events.failed(errorName(e))
        }

        override fun onOutputFormatChanged(codec: MediaCodec, format: MediaFormat) = Unit
    }

    private fun take(data: ByteBuffer, info: MediaCodec.BufferInfo) {
        if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0) {
            header = ByteArray(info.size).also(data::get)
            return
        }
        val key = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
        val time = stamps.of(info.presentationTimeUs * 1_000, System.nanoTime(), SystemClock.elapsedRealtimeNanos()) / 1_000
        if (key && ownHeader) {
            val whole = ByteBuffer.allocate(header.size + info.size).put(header).put(data)
            whole.flip()
            events.picture(true, whole, whole.remaining(), time)
        } else {
            events.picture(key, data, info.size, time)
        }
    }

    override fun start(video: Video): Surface {
        stop()
        val name = VideoEncoders.nameFor(video.size, maxOf(video.fps, RATE))
        val made = if (name != null) MediaCodec.createByCodecName(name)
        else MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
        codec = made
        fun configure(format: MediaFormat) {
            // Before configure, and again after a reset, which forgets it.
            made.setCallback(callback, handler)
            made.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        }
        try {
            // An encoder may refuse to put its header in front (documented): then it is done here.
            ownHeader = try {
                configure(videoFormat(video))
                false
            } catch (e: RuntimeException) {
                made.reset()
                configure(videoFormat(video).apply { removeKey(MediaFormat.KEY_PREPEND_HEADER_TO_SYNC_FRAMES) })
                true
            }
            val drawn = made.createInputSurface()
            surface = drawn
            made.start()
            return drawn
        } catch (e: RuntimeException) {
            stop()
            throw e
        }
    }

    override fun wantKey() = tell(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0)

    override fun pause(on: Boolean) = tell(MediaCodec.PARAMETER_KEY_SUSPEND, if (on) 1 else 0)

    private fun tell(what: String, value: Int) {
        val codec = codec ?: return
        try {
            codec.setParameters(Bundle().apply { putInt(what, value) })
        } catch (e: IllegalStateException) {
            events.failed(errorName(e))
        }
    }

    override fun stop() {
        val old = codec
        codec = null
        header = ByteArray(0)
        runCatching { old?.stop() }
        runCatching { old?.release() }
        runCatching { surface?.release() }
        surface = null
    }
}
