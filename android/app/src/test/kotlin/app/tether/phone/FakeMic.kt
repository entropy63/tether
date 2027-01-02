package app.tether.phone

import app.tether.phone.camera.Mic
import app.tether.phone.camera.Microphone
import app.tether.phone.camera.SoundCoder
import java.nio.ByteBuffer
import java.util.concurrent.CopyOnWriteArrayList

/** Every microphone and every encoder that was made, and what goes wrong with them. Faster than a real one. */
internal class FakeEars {
    val mics = CopyOnWriteArrayList<FakeMic>()
    val coders = CopyOnWriteArrayList<FakeCoder>()
    /** Android does not give it. */
    @Volatile var refused = false
    @Volatile var noCoder = false

    /** All that is open now. */
    val open get() = mics.count { !it.closed } + coders.count { !it.closed }

    fun listen(events: Microphone.Events, againMs: Long = 20) = Microphone(
        events,
        { if (refused) throw SecurityException("no") else FakeMic().also(mics::add) },
        { if (noCoder) throw IllegalStateException("none") else FakeCoder().also(coders::add) },
        againMs,
    )
}

internal class FakeMic : Mic {
    @Volatile var closed = false
    @Volatile var dead = false
    @Volatile override var muted = false

    override fun read(into: ByteArray) {
        check(!closed) { "closed" }
        Thread.sleep(1)
        check(!dead) { "read -6" }
        into.fill(1)
    }

    override fun heard(): Mic.Heard? = null
    override fun close() {
        closed = true
    }
}

/** One frame behind, as a real one. */
internal class FakeCoder : SoundCoder {
    @Volatile var closed = false
    @Volatile var dead = false
    private var before: Long? = null

    override fun put(pcm: ByteArray, time: Long, done: (ByteBuffer, Int, Long) -> Unit) {
        check(!dead) { "encoder full" }
        check(pcm.size == 2048)
        before?.let { done(ByteBuffer.wrap(ByteArray(340) { 9 }), 340, it) }
        before = time
    }

    override fun close() {
        closed = true
    }
}
