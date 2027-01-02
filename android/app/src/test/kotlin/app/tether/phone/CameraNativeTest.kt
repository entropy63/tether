package app.tether.phone

import android.graphics.SurfaceTexture
import android.os.HandlerThread
import android.view.Surface
import app.tether.phone.camera.CameraDesk
import app.tether.phone.camera.CameraFacts
import app.tether.phone.camera.CameraLine
import app.tether.phone.camera.CameraMemory
import app.tether.phone.camera.CameraRecord
import app.tether.phone.camera.CameraRunner
import app.tether.phone.camera.CameraSender
import app.tether.phone.camera.CuttingEye
import app.tether.phone.camera.Heat
import app.tether.phone.camera.LinkCameraPort
import app.tether.phone.camera.Look
import app.tether.phone.camera.VideoSize
import app.tether.phone.camera.lensesOf
import app.tether.phone.data.PcStore
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.CameraAnswers
import app.tether.phone.link.CameraCall
import app.tether.phone.link.CameraInfo
import app.tether.phone.link.CameraNo
import app.tether.phone.link.CameraView
import app.tether.phone.link.NativeLink
import app.tether.phone.link.PhotoAsk
import app.tether.phone.link.PhotoNo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeNotNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.File
import java.nio.ByteBuffer
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.concurrent.thread

/** The camera's calls on the real core, against the pretend PC. Runs only with `-PhostNativeTest=true`. */
@RunWith(RobolectricTestRunner::class)
class CameraNativeTest {
    @get:Rule val folder = TemporaryFolder()

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 15_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what" }
            Thread.sleep(20)
        }
    }

    private inner class Pretend(val pc: File, val link: NativeLink, val store: PcStore) {
        val port = LinkCameraPort(link, store) { true }
        fun log() = File(pc, "camera.log").let { if (it.exists()) it.readLines() else emptyList() }
        fun put(name: String) = File(pc, name).createNewFile()
        fun write(name: String, text: String) = File(pc, "$name.new").run {
            writeText(text)
            check(renameTo(File(pc, name)))
        }
        fun take(name: String) = File(pc, name).delete()
        fun session() = (Answers.open(link.open(store.identity()!!, store.record()!!)) as Answer.Ok).value.handle
        fun waitAll(handle: Long, secs: Int, on: Int, seen: Long, lenses: String = LENSES) =
            (CameraAnswers.wokenAll(link.waitAll(handle, secs, 0, -1, -1, on, seen, lenses)) as Answer.Ok).value.camera
    }

    private fun pretend(before: (File) -> Unit = {}, test: Pretend.() -> Unit) {
        val program = System.getProperty("tether.fakePc")
        assumeNotNull(program)
        val pc = folder.newFolder("pc")
        before(pc)
        val fake = ProcessBuilder(program, "127.0.0.1", pc.path).inheritIO().start()
        try {
            val qr = File(pc, "qr.txt")
            until("the pretend PC") { qr.length() > 0 }
            val link = NativeLink()
            val store = PcStore(folder.newFolder("phone"), FlipBox())
            val identity = link.newIdentity()
            val paired = Answers.record(link.pair(identity, qr.readText().trim(), "Test phone")) as Answer.Ok
            store.saveIdentity(identity)
            store.savePaired(paired.value)
            Pretend(pc, link, store).test()
        } finally {
            fake.destroy()
        }
    }

    private companion object {
        const val LENSES = """[{"id":"0","front":false,"kind":"main","zoom":100,"most":800,"moves":true,"sizes":[720,1080,2160],""" +
            """"rates":[{"fps":15,"most":2160},{"fps":30,"most":2160},{"fps":60,"most":1080}]},""" +
            """{"id":"0+","front":false,"kind":"auto","zoom":100,"least":60,"most":3000,"sizes":[720,1080]},""" +
            """{"id":"1","front":true,"kind":"front","zoom":100,"sizes":[360,720,1080]}]"""
    }

    /** Beats until the PC has said [byte]. */
    private fun CameraLine.hear(byte: Char): Boolean {
        repeat(200) {
            val said = swap(4, ByteArray(0), 0) ?: return false
            if (said.contains(byte.code.toByte())) return true
            Thread.sleep(20)
        }
        return false
    }

    @Test
    fun called_and_sending() = pretend {
        val waiting = session()
        assertEquals(true, (Answers.state(link.state(waiting)) as Answer.Ok).value.camera)
        assertNull(waitAll(waiting, 0, on = 1, seen = 0))
        write("camera-call", "1080")
        val call = waitAll(waiting, 20, on = 1, seen = 0)!!
        // At first the front camera, and no more than 720 lines although the app has opened more.
        assertEquals(CameraCall(call.call, "1", 1280, 720, 30), call)

        val line = (port.open(call.call) as Answer.Ok).value
        assertEquals(CameraInfo("1", 1280, 720, 30, 4_000_000), line.info)
        line.swap(3, byteArrayOf(1, 1, 0), 3)
        // Only the first bytes of a bigger array are sent.
        line.swap(2, ByteArray(500) { 1 }, 400)
        line.swap(1, ByteArray(500) { 2 }, 30)
        until("the pictures") { "picture false 30" in log() }
        assertEquals(listOf("open ${call.call} 1 720", "look 1 true 0", "picture true 400", "picture false 30"), log())
        assertTrue(line.hear('a'))
        // 4K in one picture.
        line.swap(2, ByteArray(3 shl 20) { 3 }, 3 shl 20)
        until("the large one") { log().last() == "picture true ${3 shl 20}" }

        // Chosen here, and back again there.
        assertTrue(port.side(front = false))
        assertTrue(line.hear('u'))
        assertEquals(CameraInfo("0", 1280, 720, 30, 4_000_000, steady = true), line.use())
        val asking = session()
        val state = (Answers.state(link.state(asking)) as Answer.Ok).value
        assertEquals(false to true, state.cameraFront to state.cameraChosen?.here)
        link.close(asking)
        write("camera-quality", "2160")
        assertTrue(line.hear('u'))
        // No more than the app has opened.
        assertEquals(CameraInfo("0", 1920, 1080, 30, 8_000_000, steady = true), line.use())
        for ((rate, info) in listOf(
            "60" to CameraInfo("0", 1920, 1080, 60, 12_000_000, steady = true),
            "0" to CameraInfo("0", 1920, 1080, 30, 8_000_000),
            "15" to CameraInfo("0", 1920, 1080, 15, 4_800_000, steady = true),
        )) {
            write("camera-rate", rate)
            assertTrue(line.hear('u'))
            assertEquals(info, line.use())
        }
        // Another part of it, and only that.
        write("camera-view", "250 -1000 40")
        assertTrue(line.hear('v'))
        assertEquals(CameraInfo("0", 1920, 1080, 15, 4_800_000, CameraView(250, -1000, 40), steady = true), line.use())
        write("camera-auto", "1")
        assertTrue(line.hear('u'))
        assertEquals("0+", line.use()!!.lens)
        write("camera-view", "60 0 0")
        assertTrue(line.hear('v'))
        assertEquals(CameraView(60), line.use()!!.view)
        put("camera-flip")
        assertTrue(line.hear('u'))
        assertEquals("1", line.use()!!.lens)

        take("camera-call")
        assertEquals(0L, waitAll(waiting, 20, on = 1, seen = call.call)!!.call)
        // The PC lets go: "s", and after that it is over.
        until("the end") { line.swap(4, ByteArray(0), 0) == null }
        until("the PC heard it") { log().last() == "closed" }
        link.close(waiting)
    }

    /**
     * A phone whose camera zooms only into the middle, as the owner's: the person drags on the PC, and everything
     * here but the camera, the encoder and OpenGL is the real thing.
     */
    @Test
    fun dragged_on_the_pc_with_a_camera_that_cannot_move() = pretend {
        val lenses = lensesOf(
            listOf(
                CameraFacts(
                    "1", CameraFacts.Facing.Front, true, 25f, 36f, 24f, 270,
                    listOf(720, 1080, 2160).map { VideoSize(it / 9 * 16, it) to 30.0 }, mostCrop = 8f, offCentre = false,
                ),
            ),
        ) { _, _ -> true }
        val waiting = session()
        put("camera-call")
        val call = waitAll(waiting, 20, on = 1, seen = 0, lenses.toJson())!!

        val thread = HandlerThread("test-camera").apply { start() }
        val toEncoder = Surface(SurfaceTexture(0))
        val encoder = FakeEncoder(toEncoder)
        lateinit var camera: FakeSwitchEye
        lateinit var cutter: FakeCutter
        val memory = object : CameraMemory {
            override var stopped = 0L
        }
        val runner = CameraRunner(
            port, CameraDesk({ lenses }, { false }, memory), CameraRecord(File(pc, "record.txt")),
            eye = { handler, events ->
                CuttingEye(
                    handler, events, { FakeSwitchEye(it).also { made -> camera = made } },
                    { FakeCutter(it, Surface(SurfaceTexture(0))).also { made -> cutter = made } },
                    { lens, error -> error("${lens.id}: $error") },
                )
            },
            encoder = { _, events -> encoder.also { it.events = events } },
            body = { _, events -> FakeBody().also { it.events = events } },
            show = {}, forget = {}, cannotHold = {}, looper = thread.looper, clock = { System.nanoTime() / 1_000_000 },
            microphone = { error("none") },
        )
        val hand = android.os.Handler(thread.looper)
        var giving = true
        val pictures = thread {
            while (giving) {
                hand.post { if (encoder.running) encoder.give(key = true) }
                Thread.sleep(20)
            }
        }
        fun drag(zoom: Int, x: Int, y: Int) {
            write("camera-view", "$zoom $x $y")
            until("the PC has read it") { !File(pc, "camera-view").exists() }
        }
        try {
            runner.started()
            runner.called(call)
            until("video") { log().any { it.startsWith("picture") } }
            drag(300, 0, 0)
            until("zoomed by the camera") { camera.did.last() == FakeSwitchEye.Did.Look(CameraView(300)) }
            drag(300, 100, -50)
            until("the first move") { runCatching { cutter.views.isNotEmpty() }.getOrDefault(false) }
            hand.post { cutter.events.ready(cutter.whole) }
            until("the whole picture") { camera.target === cutter.whole }
            hand.post { cutter.events.drew() }
            val did = camera.did.size
            for (x in 200..1000 step 100) drag(300, x, -x)
            until("the corner") { cutter.views.last() == CameraView(300, 1000, -1000) }
            assertTrue("on the way there too: ${cutter.views}", cutter.views.size > 3)
            assertEquals("nothing was asked of the camera", did, camera.did.size)
            assertEquals("one connection, no other size", 1, log().count { it.startsWith("open") })
            assertEquals(1, encoder.started.size)

            runner.stopPressed()
            until("the end") { log().last() == "closed" }
            until("all given back") { cutter.stopped && camera.target == null && !encoder.running }
        } finally {
            giving = false
            pictures.join()
            runner.off()
        }
        link.close(waiting)
    }

    @Test
    fun a_photo_goes_beside_the_video() = pretend {
        val waiting = session()
        put("camera-call")
        // On, photos and times.
        val call = waitAll(waiting, 20, on = 1 + 4 + 8, seen = 0)!!.call
        val line = (port.open(call) as Answer.Ok).value
        assertTrue(line.info.times)
        line.swap(6, ByteArray(8).also { it[7] = 5 }, 8)
        line.swap(2, ByteArray(40) { 1 }, 40)
        until("its time") { log().takeLast(2) == listOf("time 5", "picture true 40") }
        fun press(number: Long): PhotoAsk {
            write("camera-photo", "$number")
            assertTrue(line.hear('f'))
            return line.photo()!!.also { assertNull("once", line.photo()) }
        }
        val ask = press(3)
        assertEquals(PhotoAsk(3, call), ask)
        val jpeg = ByteArray(6_000_000) { (it / 9).toByte() }
        assertTrue(port.photo(ask, jpeg))
        val sum = jpeg.fold(0u) { sum, byte -> sum * 31u + byte.toUByte() }
        until("the photo") { log().last() == "photo 3 6000000 $sum" }
        // Not a second time. The PC knows, and nothing has to be said.
        assertTrue(port.photo(ask, jpeg))
        // Its disk is full: the same.
        assertTrue(port.photo(press(999), jpeg))
        press(4)
        line.swap(8, ByteArray(9).also { it[7] = 4; it[8] = PhotoNo.Failed.byte.code.toByte() }, 9)
        until("the refusal") { log().last() == "no photo 4 Failed" }
        val last = press(5)
        link.cut(waiting)
        line.cut()
        assertTrue("the answer of a PC whose call is over is an answer", port.photo(last.copy(call = call + 1), jpeg))
    }

    @Test
    fun sound_goes_beside_the_video_while_the_pc_wants_it() = pretend {
        val waiting = session()
        put("camera-call")
        // On, and sound.
        val call = waitAll(waiting, 20, on = 1 + 16, seen = 0)!!.call
        val line = (port.open(call) as Answer.Ok).value
        val runner = CameraSender(line, Look(0, false, Heat.Fine), 30, object : CameraSender.Events {
            override fun room() = Unit
            override fun wantKey() = Unit
            override fun use(info: CameraInfo) {
                infos.add(info)
            }
            override fun photo(ask: PhotoAsk) = Unit
            override fun over() = Unit
            override fun lost() = Unit
        })
        runner.sound(ByteBuffer.wrap(ByteArray(300)), 300, 1)
        write("camera-sound", "1")
        until("it is wanted") { infos.lastOrNull()?.sound == true }
        runner.sound(ByteBuffer.wrap(ByteArray(340)), 340, 5_000_000_000)
        runner.noSound(5_000_021_333)
        until("the sound") { log().last() == "sound 5000021333 0" }
        write("camera-sound", "0")
        until("no more") { infos.lastOrNull()?.sound == false }
        runner.sound(ByteBuffer.wrap(ByteArray(300)), 300, 6_000_000_000)
        runner.end(CameraNo.Stopped)
        until("the end") { log().last() == "closed" }
        assertEquals(listOf("sound 5000000000 340", "sound 5000021333 0"), log().filter { it.startsWith("sound") })
        link.close(waiting)
    }

    private val infos = CopyOnWriteArrayList<CameraInfo>()

    @Test
    fun the_end_is_told_with_its_reason() = pretend {
        val waiting = session()
        put("camera-call")
        val call = waitAll(waiting, 20, on = 1, seen = 0)!!.call
        val line = (port.open(call) as Answer.Ok).value
        line.swap(5, byteArrayOf(CameraNo.Stopped.byte.code.toByte()), 1)
        line.cut()
        until("the end") { log().last() == "closed" }
        assertEquals(listOf("open $call 1 720", "end stopped", "closed"), log())
        for (why in CameraNo.entries) assertTrue(why.wire, port.sayNo(call, why))
        until("the reasons") { log().size == 3 + CameraNo.entries.size }
        assertEquals(CameraNo.entries.map { "no $call ${it.wire}" }, log().drop(3))
        link.close(waiting)
    }

    @Test
    fun a_pc_without_a_camera_and_one_that_has_it_off() = pretend(before = { File(it, "camera-none").createNewFile() }) {
        val waiting = session()
        assertNull((Answers.state(link.state(waiting)) as Answer.Ok).value.camera)
        link.close(waiting)
    }

    @Test
    fun cut_from_another_thread() = pretend {
        val waiting = session()
        put("camera-call")
        val call = waitAll(waiting, 20, on = 1, seen = 0)!!.call
        val line = (port.open(call) as Answer.Ok).value
        val sending = thread { while (line.swap(1, ByteArray(100_000), 100_000) != null) Unit }
        Thread.sleep(200)
        line.cut()
        sending.join(1_000)
        assertTrue(!sending.isAlive)
        link.cut(waiting)
    }
}
