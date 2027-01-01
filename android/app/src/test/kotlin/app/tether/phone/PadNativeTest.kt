package app.tether.phone

import app.tether.phone.data.PcStore
import app.tether.phone.input.pad.ButtonSize
import app.tether.phone.input.pad.GamepadLayout
import app.tether.phone.input.pad.LinkPadPort
import app.tether.phone.input.pad.PadButton
import app.tether.phone.input.pad.PadLink
import app.tether.phone.input.pad.PadNo
import app.tether.phone.input.pad.PadOpened
import app.tether.phone.input.pad.PadSession
import app.tether.phone.input.pad.PadState
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.NativeLink
import app.tether.phone.link.Network
import app.tether.phone.ui.pad.PadHands
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeNotNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/**
 * The gamepad through the real core to a pretend PC on this machine: what the fingers do is what
 * the PC reads. Runs only with `-PhostNativeTest=true`.
 */
@RunWith(RobolectricTestRunner::class)
class PadNativeTest {
    @get:Rule val folder = TemporaryFolder()

    private val link = NativeLink()
    private val asked = CopyOnWriteArrayList<Pair<Int, Int>>()
    private lateinit var pcFolder: File
    private lateinit var fake: Process
    private lateinit var store: PcStore
    private lateinit var port: LinkPadPort

    @Before
    fun pair() {
        val program = System.getProperty("tether.fakePc")
        assumeNotNull(program)
        pcFolder = folder.newFolder("pc")
        fake = ProcessBuilder(program, "127.0.0.1", pcFolder.path).inheritIO().start()
        val qr = File(pcFolder, "qr.txt")
        within(20_000, "the pretend PC") { qr.length() > 0 }
        store = PcStore(folder.newFolder("phone"), FlipBox())
        val identity = link.newIdentity()
        store.saveIdentity(identity)
        store.savePaired((Answers.record(link.pair(identity, qr.readText().trim(), "Test phone")) as Answer.Ok).value)
        val wifi = object : Network {
            override fun useWifi() = true
            override fun watch(onChange: () -> Unit) = Unit
            override fun stopWatching() = Unit
        }
        port = LinkPadPort(link, store, wifi) { true }
    }

    @After
    fun stop() {
        if (::fake.isInitialized) fake.destroy()
    }

    /** What the PC read whenever other buttons were held, in its own words. */
    private val log get() = File(pcFolder, "pad.log").let { if (it.exists()) it.readLines() else emptyList() }

    private fun PadState.said() =
        "PadState { buttons: $buttons, lt: $lt, rt: $rt, lx: $lx, ly: $ly, rx: $rx, ry: $ry }"

    private fun hears(state: PadState) = within(5_000, "${state.said()} in $log") { log.lastOrNull() == state.said() }

    private fun session() = PadSession(port, { large, small -> asked += large to small }, hurry = {})
        .also { within(10_000, "connected") { it.ui.value.connected } }

    @Test
    fun the_pc_reads_what_the_fingers_do_and_the_phone_what_the_game_asks() {
        val opened = Answers.open(link.open(store.identity()!!, store.record()!!)) as Answer.Ok
        assertTrue((Answers.state(link.state(opened.value.handle)) as Answer.Ok).value.gamepad)
        link.close(opened.value.handle)

        val session = session()
        val hands = PadHands(GamepadLayout.of(824f, 384f, ButtonSize.Medium), { 0 })
        hands.session = session
        // Left thumb straight up, right thumb to the right and then down, left trigger and A.
        hands.down(1, 134f, 190f, 0)
        hands.move(1, 134f, 110f)
        hands.down(2, 90f, 40f, 0)
        hands.down(3, 690f, 246f, 0)
        hears(PadState(PadButton.A, lt = 255, ly = 32_767))
        within(5_000, "$asked") { (80 to 40) in asked }
        hands.up(3, 100)
        hands.down(4, 560f, 284f, 200)
        hands.move(4, 700f, 284f)
        hands.down(5, 734f, 40f, 300)
        hands.down(3, 746f, 190f, 400)
        hears(PadState(PadButton.B, lt = 255, rt = 255, ly = 32_767, rx = 32_767))
        hands.up(3, 500)
        hands.move(4, 560f, 350f)
        hands.down(3, 690f, 246f, 600)
        hears(PadState(PadButton.A, lt = 255, rt = 255, ly = 32_767, ry = -32_767))
        within(5_000, "$asked") { (207 to 103) in asked }
        hands.cancel()
        hears(PadState())
        within(5_000, "still") { asked.last() == 0 to 0 }

        // Each bit is its own, and every number arrives with its sign.
        for (bit in 0..15) {
            val button = 1 shl bit
            if (button == PadButton.LEAVE) continue
            val state = PadState(button, bit, 255 - bit, -32_767 + bit, 32_767 - bit, -1 - bit, bit)
            session.set(state.keys, state.sticks)
            hears(state)
        }

        val locked = File(pcFolder, "locked").apply { createNewFile() }
        within(5_000, "locked") { session.ui.value == PadLink(connected = true, locked = true) }
        locked.delete()
        within(5_000, "unlocked") { session.ui.value == PadLink(connected = true) }

        session.close()
        within(5_000, "closed") { session.finished }
        // Heard as a page that was closed, once, and not as a link that was lost.
        within(5_000, "$log") { log.last() == "left" }
        assertEquals(1, log.count { it == "left" })
        assertFalse("$log", "silent" in log)
    }

    @Test
    fun each_reason_of_the_pc_is_the_one_the_page_shows() {
        val reasons = mapOf(
            "no_driver" to PadNo.NoDriver, "driver_off" to PadNo.DriverOff, "driver_old" to PadNo.DriverOld,
            "taken" to PadNo.Taken, "not_allowed" to PadNo.NotAllowed, "failed" to PadNo.Failed,
            "of_a_newer_pc" to PadNo.Failed,
        )
        for ((why, no) in reasons) {
            File(pcFolder, "pad-no").writeText(why)
            assertEquals(why, PadOpened.No(no), port.open())
        }
    }

    @Test
    fun a_pc_that_is_gone_is_a_lost_link() {
        val session = session()
        fake.destroy()
        within(5_000, "lost") { session.ui.value == PadLink() }
        assertEquals(PadOpened.Lost, port.open())
        session.close()
        within(20_000, "closed") { session.finished }
    }
}
