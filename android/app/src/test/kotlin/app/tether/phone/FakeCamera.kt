package app.tether.phone

import android.view.Surface
import app.tether.phone.camera.CameraBody
import app.tether.phone.camera.CameraLine
import app.tether.phone.camera.CameraPort
import app.tether.phone.camera.Encoder
import app.tether.phone.camera.Eye
import app.tether.phone.camera.Heat
import app.tether.phone.camera.Lens
import app.tether.phone.camera.Video
import app.tether.phone.link.Answer
import app.tether.phone.link.CameraInfo
import app.tether.phone.link.CameraNo
import app.tether.phone.link.CameraView
import java.nio.ByteBuffer
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch

/** A camera that opens when the test says so. */
internal class FakeEye : Eye {
    lateinit var events: Eye.Events
    val opened = CopyOnWriteArrayList<Lens>()
    @Volatile var open = false
    @Volatile var watching = false
    /** Thrown by the next [open]. */
    @Volatile var breaks: RuntimeException? = null

    /** Every part that was asked for, the one it was opened with first. */
    val looks = CopyOnWriteArrayList<CameraView>()
    /** The camera goes away under the next [look]. */
    @Volatile var lostAtLook = false

    val videos = CopyOnWriteArrayList<Video>()

    override fun open(lens: Lens, video: Video, view: CameraView, target: Surface) {
        breaks?.let { throw it }
        opened.add(lens)
        videos.add(video)
        looks.add(view)
        open = true
        events.opened()
    }

    override fun look(view: CameraView) {
        looks.add(view)
        if (lostAtLook) {
            lostAtLook = false
            open = false
            events.failed("CAMERA_DISCONNECTED")
        }
    }

    override fun close() {
        open = false
    }

    override fun watch(on: Boolean) {
        watching = on
    }
}

internal class FakeEncoder(private val surface: Surface) : Encoder {
    lateinit var events: Encoder.Events
    val started = CopyOnWriteArrayList<Video>()
    @Volatile var running = false
    @Volatile var paused = false
    @Volatile var keys = 0

    override fun start(video: Video): Surface {
        started.add(video)
        running = true
        paused = false
        return surface
    }

    override fun wantKey() {
        keys++
    }

    override fun pause(on: Boolean) {
        paused = on
    }

    override fun stop() {
        running = false
    }

    fun give(key: Boolean, size: Int = 10) = events.picture(key, ByteBuffer.wrap(ByteArray(size) { 7 }), size)
}

internal class FakeBody : CameraBody {
    lateinit var events: CameraBody.Events
    @Volatile var awake = false
    @Volatile var feels = false
    @Volatile var heat = Heat.Fine
    @Volatile var quarter = 0
    @Volatile var locked = false
    @Volatile var signs = 0
    override fun awake(on: Boolean) {
        awake = on
    }
    override fun feelHeat(on: Boolean) {
        feels = on
    }
    override fun heat() = heat
    override fun quarter() = quarter
    override fun locked() = locked
    override fun sign() {
        signs++
    }
}

/** What the PC got, and what it says. */
internal class FakeLine(override val info: CameraInfo = CameraInfo("1", 1280, 720, 30, 4_000_000)) : CameraLine {
    class Packet(val kind: Int, val data: ByteArray)

    val got = CopyOnWriteArrayList<Packet>()
    /** Every picture is answered at once. */
    @Volatile var takes = true
    /** Said with the next answer. */
    @Volatile var says = ""
    @Volatile var broken = false
    @Volatile var cuts = 0
    @Volatile var closed = false
    /** Holds up every packet until it is opened. */
    @Volatile var stuck: CountDownLatch? = null

    /** What the PC wants after its "u". */
    @Volatile var wanted = info
    @Volatile var asked = 0
    override fun use() = wanted.also { asked++ }

    fun kinds() = got.map { it.kind }.filter { it != 4 }

    override fun swap(kind: Int, data: ByteArray, size: Int): ByteArray? {
        stuck?.await()
        if (broken || cuts > 0) return null
        got.add(Packet(kind, data.copyOf(size)))
        val said = says + if (takes && kind in 1..2) "a" else ""
        says = ""
        return said.toByteArray()
    }

    override fun cut() {
        cuts++
    }

    override fun close() {
        closed = true
    }
}

internal class FakeCameraPort : CameraPort {
    /** The answers to [open], in order; the last one stays. */
    val answers = CopyOnWriteArrayList<Answer<CameraLine>>()
    val opened = CopyOnWriteArrayList<Long>()
    val no = CopyOnWriteArrayList<Pair<Long, CameraNo>>()

    override fun open(call: Long): Answer<CameraLine> {
        opened.add(call)
        return if (answers.size > 1) answers.removeAt(0) else answers.first()
    }

    val sides = CopyOnWriteArrayList<Boolean>()
    override fun side(front: Boolean) = sides.add(front)
    override fun sayNo(call: Long, why: CameraNo): Boolean = no.add(call to why)
}
