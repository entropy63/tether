package app.tether.phone

import app.tether.phone.find.PcKnows
import app.tether.phone.find.RingPort
import app.tether.phone.link.Answer
import app.tether.phone.link.CameraReady
import app.tether.phone.link.LinkCode
import app.tether.phone.link.Opened
import app.tether.phone.link.Woken
import app.tether.phone.link.WokenAll
import org.junit.Assert.assertEquals
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/** A PC that waits with its answers until a test gives them. */
internal class FakeRingPort : RingPort {
    val answers = LinkedBlockingQueue<Answer<Long?>>()
    val asked = CopyOnWriteArrayList<Long>()
    /** Each connection, in order; [home] are those over the home network only. */
    val home = CopyOnWriteArrayList<Long>()
    val opened = CopyOnWriteArrayList<Long>()
    val closed = CopyOnWriteArrayList<Long>()

    override fun open(identity: ByteArray, record: String): Answer<Opened> {
        val handle = opened.size + 1L
        opened.add(handle)
        return Answer.Ok(Opened(handle, record))
    }

    override fun openHome(identity: ByteArray, record: String): Answer<Opened> =
        open(identity, record).also { home.add((it as Answer.Ok).value.handle) }

    override fun wait(handle: Long, secs: Int, seen: Long): Answer<Long?> {
        assertEquals(120, secs)
        asked.add(seen)
        return answers.orCut(handle) ?: Answer.Error(LinkCode.Unreachable)
    }

    val watched = CopyOnWriteArrayList<Boolean>()
    val pauseAnswers = LinkedBlockingQueue<Woken>()

    override fun waitWatching(handle: Long, secs: Int, seen: Long, paused: Boolean): Answer<Woken> {
        watched.add(paused)
        return pauseAnswers.orCut(handle)?.let { Answer.Ok(it) } ?: Answer.Error(LinkCode.Unreachable)
    }

    /** Blocks, as the real one does, until the PC has something to say or the connection is cut. */
    private fun <T> LinkedBlockingQueue<T>.orCut(handle: Long): T? {
        val end = System.currentTimeMillis() + 10_000
        while (System.currentTimeMillis() < end && handle !in cuts) poll(5, TimeUnit.MILLISECONDS)?.let { return it }
        return null
    }

    /** What the PC has: a use for a phone's camera, and downloads. */
    @Volatile var camera = false
    @Volatile var downloads = false
    val askedKnows = CopyOnWriteArrayList<Long>()

    override fun knows(handle: Long): Answer<PcKnows> {
        askedKnows.add(handle)
        return Answer.Ok(PcKnows(downloads, camera))
    }

    /** One wait for everything, as it was asked. */
    data class All(val secs: Int, val paused: Boolean?, val camera: CameraReady?, val mark: Long? = null)
    val all = CopyOnWriteArrayList<All>()
    val allAnswers = LinkedBlockingQueue<Answer<WokenAll>>()
    private val nothing = Answer.Ok(WokenAll(null, null, null))

    override fun waitAll(
        handle: Long, secs: Int, seen: Long, paused: Boolean?, mark: Long?, camera: CameraReady?,
    ): Answer<WokenAll> {
        all.add(All(secs, paused, camera, mark))
        if (secs == 0) return nothing
        return allAnswers.orCut(handle) ?: Answer.Error(LinkCode.Unreachable)
    }

    val sides = CopyOnWriteArrayList<Boolean>()
    override fun side(handle: Long, front: Boolean) = sides.add(front)

    val cuts = CopyOnWriteArrayList<Long>()

    override fun cut(handle: Long) {
        cuts.add(handle)
    }

    override fun close(handle: Long) {
        closed.add(handle)
    }
}
