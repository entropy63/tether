package app.tether.phone

import app.tether.phone.data.PcStore
import app.tether.phone.data.SecretBox
import app.tether.phone.link.Answer
import app.tether.phone.link.Command
import app.tether.phone.link.Link
import app.tether.phone.link.LinkCode
import app.tether.phone.link.Network
import app.tether.phone.link.OnceResult
import app.tether.phone.link.PcStats
import app.tether.phone.link.PcRepository
import app.tether.phone.link.Phase
import app.tether.phone.widget.WidgetButton
import app.tether.phone.widget.WidgetButtons
import app.tether.phone.widget.widgetMessage
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.File
import java.util.concurrent.CompletableFuture

/** Seals by flipping bits, which is enough to see that nothing is stored as it is. */
class FlipBox : SecretBox {
    override fun seal(plain: ByteArray) = ByteArray(plain.size) { (plain[it].toInt() xor 0x5a).toByte() }
    override fun open(sealed: ByteArray) = seal(sealed)
}

private const val RECORD = """{"pc":"ab","name":"Ali-PC"}"""

private class FakeLink : Link {
    var down: String? = null
    var opens = 0
    var wakes = 0
    val open = mutableSetOf<Long>()
    val commands = mutableListOf<String>()
    var state = SampleState

    private fun answer(ok: () -> String) = down?.let { """{"error":"$it"}""" } ?: """{"ok":${ok()}}"""

    override fun newIdentity() = byteArrayOf(1, 2, 3)
    var pairs = 0
    /** While set, pairing hangs as if nobody had pressed Allow yet. */
    var personAtPc: CompletableFuture<Unit>? = null
    override fun pair(identity: ByteArray, qr: String, phoneName: String): String {
        pairs++
        personAtPc?.get()
        return answer { RECORD }
    }
    override fun open(identity: ByteArray, record: String): String {
        opens++
        return answer {
            val handle = opens.toLong()
            open += handle
            """{"handle":$handle,"record":$RECORD}"""
        }
    }
    override fun state(handle: Long) = answer { state.toJson() }
    override fun mediaReport(handle: Long, media: String) = answer { "null" }
    override fun mediaWait(handle: Long, secs: Int) = answer { "[]" }
    override fun cut(handle: Long) = close(handle)
    override fun mixerWait(handle: Long, secs: Int, seen: Long) = answer { "null" }
    override fun run(handle: Long, command: String): String {
        commands += command
        return answer { state.toJson() }
    }
    override fun input(handle: Long, events: String) = answer { """{"blocked":null}""" }
    var statsReads = 0
    override fun stats(handle: Long): String {
        statsReads++
        return answer { """{"cpu_percent":5}""" }
    }
    val waits = mutableListOf<Pair<Int, Long>>()
    override fun waitRing(handle: Long, secs: Int, seen: Long): String {
        waits += secs to seen
        return answer { """{"ring":null}""" }
    }
    override fun close(handle: Long) {
        open -= handle
    }
    override fun wake(record: String): String {
        wakes++
        return """{"ok":null}"""
    }
}

private class FakeNetwork : Network {
    var wifi = true
    var changed: () -> Unit = {}
    override fun useWifi() = wifi
    override fun watch(onChange: () -> Unit) {
        changed = onChange
    }
    override fun stopWatching() {
        changed = {}
    }
}

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class RepositoryTest {
    @get:Rule val folder = TemporaryFolder()

    private val link = FakeLink()
    private val network = FakeNetwork()
    private var allowed = true
    private val rung = mutableListOf<Long>()

    private fun test(block: suspend TestScope.(PcRepository, PcStore) -> Unit) {
        val dispatcher = StandardTestDispatcher()
        runTest(dispatcher) {
            val store = PcStore(folder.newFolder(), FlipBox(), clock = { 1234 })
            val repository = PcRepository(
                link, store, network, backgroundScope, dispatcher,
                clock = { testScheduler.currentTime }, onRing = { rung += it }, localNetworkAllowed = { allowed },
            )
            block(repository, store)
        }
    }

    private suspend fun TestScope.paired(repository: PcRepository) {
        assertEquals(Answer.Ok(Unit), repository.pair("tether1:x", "Phone"))
        repository.setVisible(true)
        runCurrent()
    }

    @Test
    fun pairing_on_a_full_phone_says_so_instead_of_closing_the_app() = test { repository, store ->
        // A folder where the new file would be written makes the write fail.
        val place = folder.root.listFiles()!!.single()
        File(place, "pc.json.new/in-the-way").mkdirs()
        assertEquals(Answer.Error(LinkCode.Failed), repository.pair("tether1:x", "Phone"))
        assertEquals(null, store.record())
    }

    @Test
    fun pairing_keeps_the_record_and_a_sealed_identity() = test { repository, store ->
        assertEquals(Phase.NotPaired, repository.ui.value.phase)
        paired(repository)
        assertEquals(RECORD, store.record())
        assertEquals(1234L, store.pairedAt())
        assertEquals(listOf<Byte>(1, 2, 3), store.identity()?.toList())
        assertEquals(Phase.Online, repository.ui.value.phase)
        assertEquals("Ali-PC", repository.ui.value.pcName)
    }

    @Test
    fun a_ring_seen_by_the_poll_is_passed_on_and_the_pc_told_once() = test { repository, store ->
        link.state = SampleState.copy(ring = 1001)
        paired(repository)
        advanceTimeBy(PcRepository.POLL_MS * 2 + 1)
        runCurrent()
        // The ringer is what rings once; the PC hears of the number once.
        assertEquals(setOf(1001L), rung.toSet())
        assertEquals(listOf(0 to 1001L), link.waits)
        assertNull(store.lastState()?.ring)
        repository.setVisible(false)
        rung.clear()
        repository.once { Command.Lock }
        assertEquals(emptyList<Long>(), rung)
    }

    @Test
    fun stats_are_read_on_the_open_session_only() = test { repository, _ ->
        assertEquals(Answer.Error(LinkCode.Unreachable), repository.stats())
        paired(repository)
        advanceTimeBy(PcRepository.POLL_MS * 5)
        runCurrent()
        assertEquals("nothing polls them", 0, link.statsReads)
        assertEquals(Answer.Ok(PcStats(cpuPercent = 5)), repository.stats())
        assertEquals(1, link.statsReads)
    }

    @Test
    fun a_failed_pairing_stores_no_record() = test { repository, store ->
        link.down = "code_expired"
        assertEquals(Answer.Error(LinkCode.CodeExpired), repository.pair("tether1:x", "Phone"))
        assertNull(store.record())
    }

    @Test
    fun one_session_polled_while_visible_and_closed_when_hidden() = test { repository, _ ->
        paired(repository)
        advanceTimeBy(30_000)
        assertEquals(1, link.opens)
        assertEquals(1, link.open.size)
        repository.setVisible(false)
        runCurrent()
        assertTrue(link.open.isEmpty())
        advanceTimeBy(60_000)
        assertEquals("nothing runs when hidden", 1, link.opens)
        repository.setVisible(true)
        runCurrent()
        assertEquals(2, link.opens)
        assertEquals(Phase.Online, repository.ui.value.phase)
    }

    @Test
    fun it_notices_the_pc_going_and_coming_back() = test { repository, _ ->
        paired(repository)
        link.down = "unreachable"
        advanceTimeBy(3_500)
        assertEquals(Phase.Off, repository.ui.value.phase)
        assertNull(repository.ui.value.state)
        assertEquals(SampleState, repository.ui.value.lastState)
        link.down = null
        advanceTimeBy(3_500)
        assertEquals(Phase.Online, repository.ui.value.phase)
    }

    @Test
    fun only_on_wifi() = test { repository, _ ->
        paired(repository)
        network.wifi = false
        network.changed()
        runCurrent()
        assertEquals(Phase.NoNetwork, repository.ui.value.phase)
        assertTrue(link.open.isEmpty())
        network.wifi = true
        network.changed()
        runCurrent()
        assertEquals(Phase.Online, repository.ui.value.phase)
    }

    @Test
    fun a_change_of_network_makes_a_new_connection() = test { repository, _ ->
        paired(repository)
        val before = link.opens
        network.changed()
        runCurrent()
        assertEquals(before + 1, link.opens)
        assertEquals(1, link.open.size)
        assertEquals(Phase.Online, repository.ui.value.phase)
    }

    @Test
    fun a_pc_that_cannot_be_reached_is_asked_less_and_less() = test { repository, _ ->
        paired(repository)
        link.down = "unreachable"
        advanceTimeBy(3_500)
        assertEquals(Phase.Off, repository.ui.value.phase)
        val before = link.opens
        advanceTimeBy(10 * 60_000L)
        // Every three seconds would be 200 tries; a minute apart is about a dozen.
        assertTrue("${link.opens - before}", link.opens - before in 8..16)
        // Looked at again at once when the network changes.
        link.down = null
        network.changed()
        runCurrent()
        assertEquals(Phase.Online, repository.ui.value.phase)
    }

    @Test
    fun says_no_way_from_here_without_calling_it_unreachable() = test { repository, _ ->
        paired(repository)
        link.down = "no_away"
        network.changed()
        runCurrent()
        assertEquals(Phase.NoAway, repository.ui.value.phase)
    }

    @Test
    fun nothing_without_the_local_network_permission() = test { repository, _ ->
        paired(repository)
        allowed = false
        repository.refresh()
        runCurrent()
        assertEquals(Phase.NoPermission, repository.ui.value.phase)
        assertTrue(link.open.isEmpty())
    }

    @Test
    fun wake_looks_every_two_seconds_for_ninety() = test { repository, _ ->
        link.down = null
        paired(repository)
        link.down = "unreachable"
        advanceTimeBy(3_500)
        val before = link.opens
        repository.wake()
        runCurrent()
        assertEquals(1, link.wakes)
        assertEquals(Phase.Waking, repository.ui.value.phase)
        advanceTimeBy(20_001)
        assertEquals(Phase.Waking, repository.ui.value.phase)
        assertTrue("${link.opens - before}", link.opens - before in 10..13)
        advanceTimeBy(72_000)
        assertEquals(Phase.Off, repository.ui.value.phase)
    }

    @Test
    fun a_forgotten_phone_stops_trying_until_it_pairs_again() = test { repository, store ->
        paired(repository)
        link.down = "not_paired"
        advanceTimeBy(3_500)
        assertEquals(Phase.Forgotten, repository.ui.value.phase)
        assertTrue(store.forgotten)
        val before = link.opens
        advanceTimeBy(30_000)
        assertEquals(before, link.opens)
        link.down = null
        repository.pair("tether1:y", "Phone")
        runCurrent()
        assertEquals(Phase.Online, repository.ui.value.phase)
    }

    @Test
    fun commands_answer_with_the_new_state() = test { repository, _ ->
        paired(repository)
        link.state = SampleState.copy(volume = 10)
        repository.send(Command.SetVolume(10))
        runCurrent()
        assertEquals(listOf("""{"do":"set_volume","percent":10}"""), link.commands)
        assertEquals(10, repository.ui.value.state?.volume)
    }

    @Test
    fun a_widget_tap_reads_first_flips_and_closes() = test { repository, store ->
        repository.pair("tether1:x", "Phone")
        val result = repository.once { WidgetButtons.command(WidgetButton.Lights, it) }
        assertEquals(OnceResult.Done, result)
        assertEquals(listOf("""{"do":"set_lights","on":false}"""), link.commands)
        assertEquals(1, link.opens)
        assertTrue(link.open.isEmpty())
        assertEquals(Phase.Online, store.status())
    }

    @Test
    fun a_widget_tap_on_an_unreachable_pc_says_so() = test { repository, store ->
        repository.pair("tether1:x", "Phone")
        link.down = "unreachable"
        val result = repository.once { Command.Sleep }
        assertEquals(OnceResult.Unreachable, result)
        assertEquals("Can't reach Ali-PC", widgetMessage(WidgetButton.Sleep, result, "Ali-PC"))
        assertEquals(Phase.Off, store.status())
    }

    @Test
    fun the_widgets_wake_needs_no_connection() = test { repository, _ ->
        repository.pair("tether1:x", "Phone")
        link.down = "unreachable"
        assertEquals(OnceResult.Done, repository.wakeOnce())
        assertEquals(1, link.wakes)
        assertEquals(0, link.opens)
    }

    private fun blocking(block: suspend CoroutineScope.(PcRepository, PcStore) -> Unit) {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val store = PcStore(folder.newFolder(), FlipBox())
        val repository = PcRepository(
            link, store, network, scope, Dispatchers.IO, System::currentTimeMillis,
        ) { allowed }
        try {
            runBlocking { withTimeout(10_000) { block(repository, store) } }
        } finally {
            link.personAtPc?.complete(Unit)
            scope.cancel()
        }
    }

    private suspend fun until(what: () -> Boolean) {
        while (!what()) delay(5)
    }

    @Test
    fun waiting_for_the_person_at_the_pc_blocks_nothing_else() = blocking { repository, _ ->
        repository.pair("tether1:x", "Phone")
        val answer = CompletableFuture<Unit>()
        link.personAtPc = answer
        val second = async(Dispatchers.IO) { repository.pair("tether1:y", "Phone") }
        until { link.pairs == 2 }
        // The widget still works with the PC paired before.
        assertEquals(OnceResult.Done, repository.once { Command.Lock })
        answer.complete(Unit)
        assertEquals(Answer.Ok(Unit), second.await())
    }

    @Test
    fun a_cancelled_pairing_is_thrown_away_even_if_the_pc_allows_it() = blocking { repository, store ->
        val answer = CompletableFuture<Unit>()
        link.personAtPc = answer
        val result = async(Dispatchers.IO) { repository.pair("tether1:x", "Phone") }
        until { link.pairs == 1 }
        repository.cancelPairing()
        answer.complete(Unit)
        assertNull(result.await())
        assertNull(store.record())
    }

    @Test
    fun a_declined_pairing_keeps_the_old_pc() = test { repository, store ->
        repository.pair("tether1:x", "Phone")
        link.down = "declined"
        assertEquals(Answer.Error(LinkCode.Declined), repository.pair("tether1:y", "Phone"))
        assertEquals(RECORD, store.record())
    }

    @Test
    fun removing_the_pc_forgets_everything() = test { repository, store ->
        paired(repository)
        repository.forget()
        assertNull(store.record())
        assertNull(store.identity())
        assertNull(store.status())
        assertTrue(link.open.isEmpty())
        assertEquals(Phase.NotPaired, repository.ui.value.phase)
    }
}
