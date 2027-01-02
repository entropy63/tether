package app.tether.phone.camera

import android.annotation.SuppressLint
import android.content.Context
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioRecord
import android.media.AudioRecordingConfiguration
import android.media.AudioTimestamp
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.media.MediaRecorder
import android.os.Process
import java.nio.ByteBuffer
import java.util.concurrent.Executor
import kotlin.concurrent.thread
import kotlin.math.abs

/** Of one channel, 48 kHz, 16 bits. What goes wrong is thrown. */
interface Mic {
    /** The next sound, as much as [into] holds. Blocks until it is there. */
    fun read(into: ByteArray)
    /** Android gives silence in place of sound: a call or another app has the microphone, or the person took it away. */
    val muted: Boolean
    /** Which sample was heard when, in nanoseconds of [System.nanoTime]. `null`: Android does not say. */
    fun heard(): Heard?
    fun close()

    class Heard(val sample: Long, val at: Long)
}

/** AAC (LC). What goes wrong is thrown. */
interface SoundCoder {
    /** [pcm]: [Microphone.SAMPLES] of them. What is done goes to [done], with the time of the sound that it was made of. */
    fun put(pcm: ByteArray, time: Long, done: (data: ByteBuffer, size: Int, time: Long) -> Unit)
    fun close()
}

/**
 * Says for each piece of sound when it began, in microseconds of the clock that the pictures have too. What Android
 * says jumps about a little, and one piece has to follow on the other.
 */
class SoundTimes {
    private var next: Long? = null

    /** [first]: the number of its first sample. [now]: it is there whole. Nanoseconds. */
    fun of(first: Long, heard: Mic.Heard?, now: Long): Long {
        val measured = heard?.run { at + nanos(first - sample) }?.takeIf { now - it in 0..LATE } ?: (now - nanos(Microphone.SAMPLES.toLong()))
        val planned = next ?: measured
        val off = measured - planned
        // Never back: a film goes only on.
        val time = if (abs(off) < JUMP) planned + off / SLOWLY else maxOf(planned, measured)
        next = time + nanos(Microphone.SAMPLES.toLong())
        return time / 1_000
    }

    private fun nanos(samples: Long) = samples * 1_000_000_000 / Microphone.RATE

    private companion object {
        /** More than this is no answer for what was just read. */
        const val LATE = 1_000_000_000L
        const val JUMP = 40_000_000L
        const val SLOWLY = 16
    }
}

/**
 * Listens from the moment it is made until [stop], on a thread of its own. Whatever happens to the microphone or the
 * encoder, this says so and tries again; the video knows nothing of it.
 */
class Microphone(
    private val events: Events,
    private val mic: () -> Mic,
    private val coder: () -> SoundCoder,
    private val againMs: Long = 5_000,
    private val clock: () -> Long = System::nanoTime,
) {
    /** Told on the microphone's thread. After [stop] at most the one that was on its way. */
    interface Events {
        /** One frame of AAC; [data] is only good during the call. [time]: when it began, in microseconds. */
        fun sound(data: ByteBuffer, size: Int, time: Long)
        /** There is sound from now on, or none until this says otherwise. [why] is for the record. */
        fun hears(on: Boolean, why: String = "")
    }

    private val lock = Object()
    @Volatile private var wanted = true
    /** What was last told. */
    private var hears: Boolean? = null

    init {
        thread(name = "tether-camera-sound", isDaemon = true) { run() }
    }

    /** From any thread, and never waits. The microphone is let go within a moment. */
    fun stop() = synchronized(lock) {
        wanted = false
        lock.notifyAll()
    }

    private fun run() {
        runCatching { Process.setThreadPriority(Process.THREAD_PRIORITY_AUDIO) }
        while (wanted) {
            val error = runCatching { listen() }.exceptionOrNull() ?: break
            tell(false, errorName(error))
            synchronized(lock) { if (wanted) lock.wait(againMs) }
        }
    }

    private fun tell(on: Boolean, why: String = "") {
        if (hears == on || !wanted) return
        hears = on
        events.hears(on, why)
    }

    private fun listen() {
        val coder = coder()
        try {
            val mic = mic()
            try {
                val pcm = ByteArray(SAMPLES * 2)
                val times = SoundTimes()
                var sample = 0L
                while (wanted) {
                    mic.read(pcm)
                    val time = times.of(sample, mic.heard(), clock())
                    sample += SAMPLES
                    val muted = mic.muted
                    if (muted) tell(false, "muted")
                    // Also silence goes through the encoder: one that counts by itself would fall behind.
                    coder.put(pcm, time) { data, size, at ->
                        if (!muted && wanted) {
                            tell(true)
                            events.sound(data, size, at)
                        }
                    }
                }
            } finally {
                runCatching { mic.close() }
            }
        } finally {
            runCatching { coder.close() }
        }
    }

    companion object {
        const val RATE = 48_000
        /** In one frame of AAC. */
        const val SAMPLES = 1024
        const val BITS = 128_000
    }
}

/** Android refuses it (thrown) without the permission. */
@SuppressLint("MissingPermission")
class AndroidMic(context: Context) : Mic {
    @Volatile private var silenced = false
    private val stamp = AudioTimestamp()
    private val news = object : AudioManager.AudioRecordingCallback() {
        override fun onRecordingConfigChanged(configs: List<AudioRecordingConfiguration>) {
            silenced = configs.any { it.isClientSilenced }
        }
    }
    private val record: AudioRecord = AudioRecord.Builder()
        .setContext(context)
        // The one that looks where the camera does, as Android's own camera apps take.
        .setAudioSource(MediaRecorder.AudioSource.CAMCORDER)
        .setAudioFormat(
            AudioFormat.Builder().setSampleRate(Microphone.RATE).setChannelMask(AudioFormat.CHANNEL_IN_MONO)
                .setEncoding(AudioFormat.ENCODING_PCM_16BIT).build(),
        )
        // A second of it, or a phone at its limit would lose some.
        .setBufferSizeInBytes(Microphone.RATE * 2)
        .build()

    init {
        try {
            record.registerAudioRecordingCallback(Executor { it.run() }, news)
            record.startRecording()
            check(record.recordingState == AudioRecord.RECORDSTATE_RECORDING) { "not recording" }
            if (record.activeRecordingConfiguration?.isClientSilenced == true) silenced = true
        } catch (e: RuntimeException) {
            close()
            throw e
        }
    }

    override fun read(into: ByteArray) {
        var has = 0
        while (has < into.size) {
            val more = record.read(into, has, into.size - has, AudioRecord.READ_BLOCKING)
            check(more > 0) { "read $more" }
            has += more
        }
    }

    override val muted get() = silenced

    override fun heard() = if (record.getTimestamp(stamp, AudioTimestamp.TIMEBASE_MONOTONIC) == AudioRecord.SUCCESS) {
        Mic.Heard(stamp.framePosition, stamp.nanoTime)
    } else {
        null
    }

    override fun close() {
        runCatching { record.unregisterAudioRecordingCallback(news) }
        runCatching { record.stop() }
        record.release()
    }
}

class AndroidSoundCoder : SoundCoder {
    private val codec = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_AAC)
    private val info = MediaCodec.BufferInfo()

    init {
        try {
            val format = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_AAC, Microphone.RATE, 1).apply {
                setInteger(MediaFormat.KEY_AAC_PROFILE, MediaCodecInfo.CodecProfileLevel.AACObjectLC)
                setInteger(MediaFormat.KEY_BIT_RATE, Microphone.BITS)
                setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, Microphone.SAMPLES * 2)
            }
            codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            codec.start()
        } catch (e: RuntimeException) {
            codec.release()
            throw e
        }
    }

    override fun put(pcm: ByteArray, time: Long, done: (ByteBuffer, Int, Long) -> Unit) {
        val free = codec.dequeueInputBuffer(WAIT_US)
        check(free >= 0) { "encoder full" }
        checkNotNull(codec.getInputBuffer(free)).put(pcm)
        codec.queueInputBuffer(free, 0, pcm.size, time, 0)
        while (true) {
            val index = codec.dequeueOutputBuffer(info, 0)
            if (index == MediaCodec.INFO_TRY_AGAIN_LATER) return
            // Another format, before the first one.
            if (index < 0) continue
            val data = codec.getOutputBuffer(index)
            if (data != null && info.size > 0 && info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0) {
                data.position(info.offset).limit(info.offset + info.size)
                done(data, info.size, info.presentationTimeUs)
            }
            codec.releaseOutputBuffer(index, false)
        }
    }

    override fun close() {
        runCatching { codec.stop() }
        codec.release()
    }

    private companion object {
        /** As long as the microphone's own buffer has room for. */
        const val WAIT_US = 500_000L
    }
}
