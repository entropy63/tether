package app.tether.phone

import app.tether.phone.data.PcStore
import app.tether.phone.link.Answer
import app.tether.phone.link.Helper
import app.tether.phone.link.Link
import app.tether.phone.link.LinkCode
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Network
import app.tether.phone.link.OnceResult
import app.tether.phone.link.PcRepository
import app.tether.phone.link.Phase
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Runnable
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/**
 * The packet was sent and the PC stays silent: it may have gone out on another Wi-Fi with
 * the same numbers as home. Then the other computer is asked, once and without a word.
 */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class WakeLaterTest {
    @get:Rule val folder = TemporaryFolder()

    private var pcOn = false
    private var refuses = "unreachable"
    private var packets = 0

    private val link = object : Link by Silent {
        override fun newIdentity() = byteArrayOf(1)
        override fun pair(identity: ByteArray, qr: String, phoneName: String) = """{"ok":{"pc":"ab","name":"My-PC"}}"""
        override fun open(identity: ByteArray, record: String) =
            if (pcOn) """{"ok":{"handle":1,"record":{"pc":"ab","name":"My-PC"}}}""" else """{"error":"$refuses"}"""
        override fun state(handle: Long) = if (pcOn) """{"ok":${SampleState.toJson()}}""" else """{"error":"unreachable"}"""
        override fun wake(record: String) = """{"ok":null}""".also { packets++ }
    }

    private val network = object : Network {
        var wifi = true
        override fun useWifi() = wifi
        override fun watch(onChange: () -> Unit) = Unit
        override fun stopWatching() = Unit
    }

    /** When the laptop was asked, in seconds since the press. */
    private val asked = mutableListOf<Long>()
    private var set = true
    private var works = true
    private var allowed = true
    private val problems = mutableListOf<LinkCode>()
    private val seen = mutableListOf<LinkUi>()

    /** While set, what is done beside the main thread takes this long to begin. */
    private var slow = 0L

    /** The PC is off, and Wake was pressed just now. */
    private fun pressed(block: suspend TestScope.(PcRepository) -> Unit) {
        val dispatcher = StandardTestDispatcher()
        runTest(dispatcher) {
            var start = 0L
            val helper = object : Helper {
                override fun known() = set
                override fun wake(within: Long): Boolean {
                    asked += (testScheduler.currentTime - start) / 1_000
                    return works
                }
            }
            val repository = PcRepository(
                link, PcStore(folder.newFolder(), FlipBox()), network, backgroundScope,
                io = object : CoroutineDispatcher() {
                    override fun dispatch(context: CoroutineContext, block: Runnable) {
                        val wait = slow
                        if (wait == 0L) return dispatcher.dispatch(context, block)
                        backgroundScope.launch {
                            delay(wait)
                            block.run()
                        }
                    }
                },
                clock = { testScheduler.currentTime }, helper = helper, localNetworkAllowed = { allowed },
            )
            assertEquals(Answer.Ok(Unit), repository.pair("tether1:x", "Phone"))
            repository.setVisible(true)
            runCurrent()
            assertEquals(Phase.Off, repository.ui.value.phase)
            backgroundScope.launch { repository.problems.toList(problems) }
            backgroundScope.launch { repository.ui.toList(seen) }
            start = testScheduler.currentTime
            repository.wake()
            runCurrent()
            assertEquals(Phase.Waking, repository.ui.value.phase)
            block(repository)
            assertTrue("nothing is said", problems.isEmpty())
            assertTrue("nothing is shown", seen.none { it.askingHelper })
        }
    }

    private fun TestScope.seconds(n: Int) {
        advanceTimeBy(n * 1_000L)
        runCurrent()
    }

    @Test
    fun a_pc_that_comes_in_time_needs_no_laptop() = pressed { repository ->
        seconds(5)
        pcOn = true
        seconds(60)
        assertEquals(Phase.Online, repository.ui.value.phase)
        assertTrue(asked.isEmpty())
    }

    @Test
    fun a_silent_pc_is_asked_for_once_and_the_time_begins_again() = pressed { repository ->
        seconds(7)
        assertTrue(asked.isEmpty())
        seconds(1)
        assertEquals(listOf(8L), asked)
        seconds(89)
        // 97 s after the press, and 89 s after the laptop's yes.
        assertEquals(Phase.Waking, repository.ui.value.phase)
        seconds(5)
        assertEquals(Phase.Off, repository.ui.value.phase)
        seconds(200)
        assertEquals(listOf(8L), asked)
        assertEquals(1, packets)
    }

    @Test
    fun a_silent_laptop_changes_nothing() {
        works = false
        pressed { repository ->
            seconds(89)
            assertEquals(Phase.Waking, repository.ui.value.phase)
            assertEquals(listOf(8L), asked)
            seconds(4)
            assertEquals(Phase.Off, repository.ui.value.phase)
        }
    }

    @Test
    fun without_an_address_nobody_is_asked() {
        set = false
        pressed { repository ->
            seconds(89)
            assertEquals(Phase.Waking, repository.ui.value.phase)
            seconds(4)
            assertEquals(Phase.Off, repository.ui.value.phase)
            assertTrue(asked.isEmpty())
        }
    }

    @Test
    fun a_second_press_does_not_ask_twice() = pressed { repository ->
        seconds(5)
        repository.wake()
        repository.wake()
        seconds(60)
        assertEquals(3, packets)
        // 8 s after the last press.
        assertEquals(listOf(13L), asked)
    }

    @Test
    fun two_presses_at_once_ask_a_silent_laptop_once() {
        works = false
        pressed { repository ->
            repository.wake()
            repository.wake()
            seconds(60)
            assertEquals(listOf(8L), asked)
        }
    }

    @Test
    fun a_second_press_whose_packet_is_still_under_way_counts_already() = pressed { repository ->
        seconds(7)
        slow = 2_000
        repository.wake()
        runCurrent()
        slow = 0
        seconds(60)
        assertEquals(2, packets)
        assertEquals(listOf(17L), asked)
    }

    @Test
    fun a_pc_removed_meanwhile_is_not_asked_for() = pressed { repository ->
        seconds(5)
        repository.forget()
        seconds(60)
        assertEquals(LinkUi(), repository.ui.value)
        assertTrue(asked.isEmpty())
    }

    @Test
    fun a_pc_paired_anew_meanwhile_is_not_asked_for() = pressed { repository ->
        seconds(5)
        repository.pair("tether1:y", "Phone")
        seconds(60)
        assertTrue(asked.isEmpty())
    }

    @Test
    fun a_pc_that_forgot_this_phone_is_not_asked_for() = pressed { repository ->
        seconds(5)
        refuses = "not_paired"
        seconds(60)
        assertEquals(Phase.Forgotten, repository.ui.value.phase)
        assertTrue(asked.isEmpty())
    }

    @Test
    fun without_a_network_nobody_is_asked() = pressed { repository ->
        seconds(5)
        network.wifi = false
        seconds(60)
        assertEquals(Phase.NoNetwork, repository.ui.value.phase)
        assertTrue(asked.isEmpty())
    }

    @Test
    fun without_the_permission_nobody_is_asked() = pressed { _ ->
        seconds(5)
        allowed = false
        seconds(60)
        assertTrue(asked.isEmpty())
    }

    @Test
    fun the_widget_leaves_it_at_the_packet() = pressed { repository ->
        pcOn = true
        seconds(3)
        repository.setVisible(false)
        assertEquals(OnceResult.Done, repository.wakeOnce())
        seconds(60)
        assertTrue(asked.isEmpty())
    }
}

/** Calls that no test here makes. */
private object Silent : Link {
    override fun newIdentity() = error("unused")
    override fun pair(identity: ByteArray, qr: String, phoneName: String) = error("unused")
    override fun open(identity: ByteArray, record: String) = error("unused")
    override fun state(handle: Long) = error("unused")
    override fun run(handle: Long, command: String) = error("unused")
    override fun input(handle: Long, events: String) = error("unused")
    override fun stats(handle: Long) = error("unused")
    override fun waitRing(handle: Long, secs: Int, seen: Long) = """{"ok":{"ring":null}}"""
    override fun mediaReport(handle: Long, media: String) = error("unused")
    override fun mediaWait(handle: Long, secs: Int) = error("unused")
    override fun mixerWait(handle: Long, secs: Int, seen: Long) = error("unused")
    override fun apps(handle: Long, seen: Long) = error("unused")
    override fun appIcons(handle: Long, ids: String) = error("unused")
    override fun close(handle: Long) = Unit
    override fun cut(handle: Long) = Unit
    override fun wake(record: String) = error("unused")
}
