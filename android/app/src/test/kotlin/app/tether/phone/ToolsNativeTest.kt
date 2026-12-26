package app.tether.phone

import app.tether.phone.data.PcStore
import app.tether.phone.find.LinkRingPort
import app.tether.phone.find.RingLoop
import app.tether.phone.find.RingTarget
import app.tether.phone.input.InputEvent
import app.tether.phone.input.LinkInputPort
import app.tether.phone.input.MouseButton
import app.tether.phone.input.PcKey
import app.tether.phone.input.PcModifier
import app.tether.phone.input.toJson
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.Blocked
import app.tether.phone.link.NativeLink
import app.tether.phone.link.Network
import app.tether.phone.link.Usage
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assume.assumeNotNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList

/**
 * Input, stats and "Find my phone" through the real core to a pretend PC on this
 * machine. Runs only with `-PhostNativeTest=true`.
 */
@RunWith(RobolectricTestRunner::class)
class ToolsNativeTest {
    @get:Rule val folder = TemporaryFolder()

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 20_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what" }
            Thread.sleep(20)
        }
    }

    @Test
    fun input_stats_and_ringing_reach_the_pretend_pc() {
        assumeNotNull(System.getProperty("tether.fakeSyncPc"))
        val pcFolder = folder.newFolder("fake")
        val fake = ProcessBuilder(System.getProperty("tether.fakeSyncPc"), pcFolder.path).inheritIO().start()
        var loop: RingLoop? = null
        try {
            val qr = File(pcFolder, "qr.txt")
            until("the pretend PC started") { qr.length() > 0 }
            val store = PcStore(folder.newFolder("phone"), FlipBox())
            val link = NativeLink()
            val identity = link.newIdentity()
            val paired = Answers.record(link.pair(identity, qr.readText(), "Test phone")) as Answer.Ok
            store.saveIdentity(identity)
            store.savePaired(paired.value)

            val wifi = object : Network {
                override fun useWifi() = true
                override fun watch(onChange: () -> Unit) {}
                override fun stopWatching() {}
            }
            val port = LinkInputPort(link, store, wifi) { true }
            val session = (port.open() as Answer.Ok).value
            val events = listOf(
                InputEvent.Move(3, -1, 16),
                InputEvent.Scroll(-120),
                InputEvent.Button(MouseButton.Left, true),
                InputEvent.Button(MouseButton.Left, false),
                InputEvent.Click(MouseButton.Right),
                InputEvent.Click(MouseButton.Middle),
                InputEvent.Key(PcKey.Backspace),
                // Characters outside the first 65536 cross into Rust whole.
                InputEvent.Text("مرحبا 👨‍👩‍👧 \"q\" \\"),
            )
            assertEquals(Answer.Ok(null), port.send(session, events.toJson()))
            assertEquals(Answer.Ok(null), port.send(session, "[]"))
            val log = File(pcFolder, "input.log")
            val lines = log.readLines().map(::JSONObject)
            assertEquals(
                listOf("move", "scroll", "button", "button", "click", "click", "key", "text"),
                lines.map { it.getString("do") },
            )
            assertEquals("مرحبا 👨‍👩‍👧 \"q\" \\", lines.last().getString("text"))
            File(pcFolder, "locked").createNewFile()
            assertEquals(Answer.Ok(Blocked.LockScreen), port.send(session, "[]"))
            File(pcFolder, "locked").delete()

            // Held keys, and every key name the phone can send, are ones the core knows.
            val keys = "abcdefghijklmnopqrstuvwxyz0123456789 -=[]\\;',./`".map { InputEvent.Key(PcKey.of("$it")!!) }
            val shortcuts = PcModifier.entries.map { InputEvent.Hold(it, true) } + keys +
                PcModifier.entries.map { InputEvent.Hold(it, false) }
            assertEquals(Answer.Ok(null), port.send(session, shortcuts.toJson()))
            val sent = log.readLines().takeLast(shortcuts.size).map(::JSONObject)
            assertEquals(shortcuts.toJson(), JSONArray(sent).toString())

            val stats = (Answers.stats(link.stats(session)) as Answer.Ok).value
            assertEquals(12, stats.cpuPercent)
            assertEquals(null, stats.cpuCelsius)
            assertEquals("RTX", stats.gpuName)
            assertEquals(Usage(305L shl 30, 500L shl 30), stats.disk)
            val state = (Answers.state(link.state(session)) as Answer.Ok).value
            assertEquals(true to true, state.input to state.stats)
            assertEquals(true, state.modifiers)
            assertEquals(true to true, state.smooth to state.middle)
            assertEquals(true, state.p1440)
            port.close(session)
            until("the PC heard the end") { log.readLines().last() == "ended" }

            val rung = CopyOnWriteArrayList<Long>()
            var seen = 0L
            val record = store.record()!!
            loop = RingLoop(
                LinkRingPort(link),
                target = { RingTarget(identity, record) },
                stamp = { "pc" },
                seen = { seen },
                ring = {
                    seen = it
                    rung.add(it)
                },
            ).also { it.start() }
            Thread.sleep(500)
            File(pcFolder, "ring").writeText("1001")
            until("rung") { rung.size == 1 }
            // The same number again rings nothing; a new one does.
            Thread.sleep(500)
            File(pcFolder, "ring").writeText("1002")
            until("rung again") { rung.size == 2 }
            assertEquals(listOf(1001L, 1002L), rung.toList())
        } finally {
            loop?.stop()
            fake.destroy()
        }
    }
}
