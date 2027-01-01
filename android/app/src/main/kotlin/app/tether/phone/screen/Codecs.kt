package app.tether.phone.screen

import android.media.MediaCodec
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Handler
import android.os.HandlerThread
import android.view.Surface

/** Android's decoders, as far as [VideoDecoder] needs them. */
interface Codecs {
    /**
     * One for pictures of this size onto [on]; throws when there is none. [careful]: Android's own in
     * software, or where there is none, the usual one without being asked to hurry.
     */
    fun open(careful: Boolean, width: Int, height: Int, on: Surface, heard: Heard): Codec

    /** Called on a thread of the codec's own. */
    interface Heard {
        /** Room for a picture. */
        fun room(index: Int)
        /** One is decoded; without [picture] there is nothing in it. */
        fun decoded(index: Int, picture: Boolean)
        fun error(why: Throwable)
    }
}

interface Codec {
    val name: String
    fun give(index: Int, data: ByteArray, offset: Int, key: Boolean)
    fun done(index: Int, draw: Boolean)
    fun stop()
}

object AndroidCodecs : Codecs {
    private const val AVC = MediaFormat.MIMETYPE_VIDEO_AVC

    override fun open(careful: Boolean, width: Int, height: Int, on: Surface, heard: Codecs.Heard): Codec {
        val software = if (careful) inSoftware(width, height) else null
        val codec = if (software != null) MediaCodec.createByCodecName(software) else MediaCodec.createDecoderByType(AVC)
        val thread = HandlerThread("tether-video").apply { start() }
        val made = AndroidCodec(codec, thread)
        val format = MediaFormat.createVideoFormat(AVC, width, height).apply {
            if (!careful) setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
            setInteger(MediaFormat.KEY_PRIORITY, 0)
            setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, maxOf(width * height, 1 shl 20))
        }
        try {
            codec.setCallback(told(heard), Handler(thread.looper))
            codec.configure(format, on, null, 0)
            codec.start()
        } catch (e: Exception) {
            val name = made.name
            made.stop()
            throw IllegalStateException("$name did not start", e)
        }
        return made
    }

    private fun inSoftware(width: Int, height: Int): String? = runCatching {
        MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.firstOrNull {
            !it.isEncoder && it.isSoftwareOnly && AVC in it.supportedTypes &&
                it.getCapabilitiesForType(AVC).videoCapabilities?.isSizeSupported(width, height) == true
        }?.name
    }.getOrNull()

    private fun told(heard: Codecs.Heard) = object : MediaCodec.Callback() {
        override fun onInputBufferAvailable(from: MediaCodec, index: Int) = heard.room(index)
        override fun onOutputBufferAvailable(from: MediaCodec, index: Int, info: MediaCodec.BufferInfo) =
            heard.decoded(index, info.size > 0)
        override fun onError(from: MediaCodec, e: MediaCodec.CodecException) = heard.error(e)
        override fun onOutputFormatChanged(from: MediaCodec, format: MediaFormat) = Unit
    }
}

private class AndroidCodec(private val codec: MediaCodec, private val thread: HandlerThread) : Codec {
    override val name: String = runCatching { codec.name }.getOrDefault("unknown")

    override fun give(index: Int, data: ByteArray, offset: Int, key: Boolean) {
        val buffer = codec.getInputBuffer(index)!!
        val size = data.size - offset
        buffer.clear()
        buffer.put(data, offset, size)
        val flags = if (key) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0
        codec.queueInputBuffer(index, 0, size, System.nanoTime() / 1000, flags)
    }

    override fun done(index: Int, draw: Boolean) = codec.releaseOutputBuffer(index, draw)

    override fun stop() {
        runCatching { codec.stop() }
        runCatching { codec.release() }
        thread.quitSafely()
    }
}
