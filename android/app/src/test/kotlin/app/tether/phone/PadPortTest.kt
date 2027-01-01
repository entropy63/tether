package app.tether.phone

import app.tether.phone.data.PcStore
import app.tether.phone.input.pad.LinkPadPort
import app.tether.phone.input.pad.PadNo
import app.tether.phone.input.pad.PadOpened
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.Link
import app.tether.phone.link.Network
import app.tether.phone.link.PcState
import java.lang.reflect.Proxy
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** The gamepad between the page and the core, in the core's own words. */
@RunWith(RobolectricTestRunner::class)
class PadPortTest {
    @get:Rule val folder = TemporaryFolder()

    private val calls = mutableListOf<String>()
    private var opens = """{"ok":{"handle":5,"record":{}}}"""
    private var starts = """{"ok":null}"""

    /** Any call but those below is a mistake. */
    private val none = Proxy.newProxyInstance(Link::class.java.classLoader, arrayOf(Link::class.java)) { _, call, _ ->
        error("${call.name} was called")
    } as Link
    private val link = object : Link by none {
        override fun open(identity: ByteArray, record: String) = opens.also { calls += "open" }
        override fun padStart(handle: Long, ask: String) = starts.also { calls += "start $handle $ask" }
        override fun padSend(handle: Long, keys: Int, sticks: Long) = 42L.also { calls += "send $handle $keys $sticks" }
        override fun close(handle: Long) { calls += "close $handle" }
        override fun cut(handle: Long) { calls += "cut $handle" }
    }
    private var allowed = true
    private var online = true
    private val network = object : Network {
        override fun useWifi() = true
        override fun online() = this@PadPortTest.online
        override fun watch(onChange: () -> Unit) = Unit
        override fun stopWatching() = Unit
    }
    private val store by lazy { PcStore(folder.newFolder("pc"), FlipBox()) }
    private val port by lazy { LinkPadPort(link, store, network) { allowed } }

    private fun pair() {
        store.saveIdentity("me".toByteArray())
        store.savePaired("""{"pc":"ab","name":"My-PC"}""")
    }

    @Test
    fun it_connects_starts_sends_and_closes() {
        pair()
        assertEquals(PadOpened.Ok(5), port.open())
        assertEquals(42L, port.send(5, 7, -9))
        port.close(5)
        port.cut(5)
        assertEquals(listOf("open", "start 5 {}", "send 5 7 -9", "close 5", "cut 5"), calls)
    }

    @Test
    fun each_refusal_has_its_reason_and_ends_the_connection() {
        pair()
        val codes = mapOf(
            "pad_no_driver" to PadNo.NoDriver, "pad_driver_off" to PadNo.DriverOff, "pad_driver_old" to PadNo.DriverOld,
            "pad_taken" to PadNo.Taken, "pad_not_allowed" to PadNo.NotAllowed, "pad_failed" to PadNo.Failed,
            "pad_of_tomorrow" to PadNo.Failed, "not_paired" to PadNo.Forgotten, "failed" to PadNo.Failed,
        )
        assertEquals(PadNo.entries.toSet(), codes.values.toSet())
        for ((code, why) in codes) {
            calls.clear()
            starts = """{"error":"$code"}"""
            assertEquals(code, PadOpened.No(why), port.open())
            assertEquals("cut 5", calls.last())
        }
        // The connection broke meanwhile: worth another try.
        for (answer in listOf("""{"error":"unreachable"}""", """{"error":"protocol"}""", "{}", "nonsense", "[]")) {
            starts = answer
            assertEquals(answer, PadOpened.Lost, port.open())
        }
    }

    @Test
    fun without_a_way_to_the_pc_it_is_lost_and_not_refused() {
        assertEquals(PadOpened.No(PadNo.Failed), port.open())
        pair()
        allowed = false
        assertEquals(PadOpened.Lost, port.open())
        allowed = true
        online = false
        assertEquals(PadOpened.Lost, port.open())
        assertTrue(calls.isEmpty())
        online = true
        opens = """{"error":"unreachable"}"""
        assertEquals(PadOpened.Lost, port.open())
        opens = """{"error":"not_paired"}"""
        assertEquals(PadOpened.No(PadNo.Forgotten), port.open())
        assertEquals(listOf("open", "open"), calls)
        // Known already: the PC is not asked again.
        store.forgotten = true
        assertEquals(PadOpened.No(PadNo.Forgotten), port.open())
        assertEquals(2, calls.size)
    }

    @Test
    fun an_older_pc_has_no_gamepad() {
        assertFalse((Answers.state("""{"ok":{"volume":40,"input":true}}""") as Answer.Ok).value.gamepad)
        assertTrue((Answers.state("""{"ok":{"volume":40,"gamepad":true}}""") as Answer.Ok).value.gamepad)
        assertTrue(Answers.storedState(PcState(gamepad = true).toJson())!!.gamepad)
        assertFalse(Answers.storedState(PcState().toJson())!!.gamepad)
    }
}
