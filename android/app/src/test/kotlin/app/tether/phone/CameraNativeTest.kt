package app.tether.phone

import app.tether.phone.camera.CameraLine
import app.tether.phone.camera.LinkCameraPort
import app.tether.phone.data.PcStore
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.CameraAnswers
import app.tether.phone.link.CameraCall
import app.tether.phone.link.CameraInfo
import app.tether.phone.link.CameraNo
import app.tether.phone.link.CameraView
import app.tether.phone.link.NativeLink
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
        fun waitAll(handle: Long, secs: Int, on: Int, seen: Long) =
            (CameraAnswers.wokenAll(link.waitAll(handle, secs, 0, -1, -1, on, seen, LENSES)) as Answer.Ok).value.camera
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
        const val LENSES = """[{"id":"0","front":false,"kind":"main","zoom":100,"most":800,"moves":true,"sizes":[720,1080,2160]},""" +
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
        assertEquals(CameraInfo("0", 1280, 720, 30, 4_000_000), line.use())
        val asking = session()
        val state = (Answers.state(link.state(asking)) as Answer.Ok).value
        assertEquals(false to true, state.cameraFront to state.cameraChosen?.here)
        link.close(asking)
        write("camera-quality", "2160")
        assertTrue(line.hear('u'))
        // No more than the app has opened.
        assertEquals(CameraInfo("0", 1920, 1080, 30, 8_000_000), line.use())
        // Another part of it, and only that.
        write("camera-view", "250 -1000 40")
        assertTrue(line.hear('v'))
        assertEquals(CameraInfo("0", 1920, 1080, 30, 8_000_000, CameraView(250, -1000, 40)), line.use())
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
