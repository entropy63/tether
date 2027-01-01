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
import app.tether.phone.ui.home.WakeStyle
import app.tether.phone.ui.home.homeUi
import app.tether.phone.widget.WidgetButton
import app.tether.phone.widget.smallNote
import app.tether.phone.widget.widgetMessage
import app.tether.phone.widget.widgetNote
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.util.concurrent.CopyOnWriteArrayList

/** Wake: the packet at home, the other computer elsewhere. */
@RunWith(RobolectricTestRunner::class)
class WakeAwayTest {
    @get:Rule val folder = TemporaryFolder()

    private val packets = AtomicInteger()
    /** What sending the packet comes to. */
    @Volatile private var packet = """{"error":"not_home"}"""

    private val link = object : Link by Unused {
        override fun newIdentity() = byteArrayOf(1)
        override fun pair(identity: ByteArray, qr: String, phoneName: String) = """{"ok":{"pc":"ab","name":"My-PC"}}"""
        override fun open(identity: ByteArray, record: String) = """{"error":"unreachable"}"""
        override fun wake(record: String) = packet.also { packets.incrementAndGet() }
    }

    private object Online : Network {
        override fun useWifi() = true
        override fun watch(onChange: () -> Unit) = Unit
        override fun stopWatching() = Unit
    }

    private val helper = object : Helper {
        @Volatile var set = true
        @Volatile var works = true
        val asked = CopyOnWriteArrayList<Long>()
        /** While set, the laptop has not answered. */
        @Volatile var waits: CountDownLatch? = null
        override fun known() = set
        override fun wake(within: Long): Boolean {
            asked += within
            waits?.await(20, TimeUnit.SECONDS)
            return works
        }
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val problems = CopyOnWriteArrayList<LinkCode>()
    private lateinit var store: PcStore

    @After
    fun end() {
        helper.waits?.countDown()
        scope.cancel()
    }

    private fun test(block: suspend CoroutineScope.(PcRepository) -> Unit) = runBlocking {
        withTimeout(20_000) {
            store = PcStore(folder.newFolder(), FlipBox())
            val repository = PcRepository(
                link, store, Online, scope, Dispatchers.IO, System::currentTimeMillis, helper = helper,
            ) { true }
            scope.launch { repository.problems.toList(problems) }
            assertEquals(Answer.Ok(Unit), repository.pair("tether1:x", "Phone"))
            repository.setVisible(true)
            until { repository.ui.value.phase == Phase.Off }
            block(repository)
        }
    }

    private suspend fun until(what: () -> Boolean) {
        while (!what()) delay(5)
    }

    @Test
    fun at_home_the_laptop_is_not_asked() = test { repository ->
        packet = """{"ok":null}"""
        repository.wake()
        until { repository.ui.value.phase == Phase.Waking }
        assertEquals(OnceResult.Done, repository.wakeOnce())
        assertEquals(2, packets.get())
        assertTrue(helper.asked.isEmpty() && problems.isEmpty())
    }

    @Test
    fun away_the_laptop_is_asked_and_then_the_pc_is_looked_for() = test { repository ->
        repository.wake()
        until { repository.ui.value.phase == Phase.Waking && !repository.ui.value.askingHelper }
        assertEquals(listOf(10_000L), helper.asked)
        assertEquals(Phase.Waking, store.status())
        assertTrue(problems.isEmpty())
    }

    @Test
    fun a_packet_that_cannot_be_sent_at_home_goes_the_same_way() = test { repository ->
        packet = """{"error":"failed"}"""
        repository.wake()
        until { repository.ui.value.phase == Phase.Waking }
        assertEquals(1, helper.asked.size)
    }

    @Test
    fun without_an_address_it_says_that_it_works_at_home_only() = test { repository ->
        helper.set = false
        repository.wake()
        until { problems.isNotEmpty() }
        assertEquals(listOf(LinkCode.NotHome), problems)
        assertEquals(OnceResult.NotHome, repository.wakeOnce())
        packet = """{"error":"failed"}"""
        assertEquals(OnceResult.Unreachable, repository.wakeOnce())
        assertTrue(helper.asked.isEmpty())
        assertEquals(Phase.Off, repository.ui.value.phase)
    }

    @Test
    fun a_laptop_that_does_not_answer_is_said_and_nothing_waits() = test { repository ->
        helper.works = false
        repository.wake()
        until { problems.isNotEmpty() && !repository.ui.value.askingHelper }
        assertEquals(listOf(LinkCode.NoHelper), problems)
        assertEquals(Phase.Off, repository.ui.value.phase)
        assertEquals(OnceResult.NoHelper, repository.wakeOnce())
        assertEquals(Phase.Off, store.status())
    }

    @Test
    fun one_press_asks_once_and_a_second_while_it_waits_not_at_all() = test { repository ->
        val answer = CountDownLatch(1)
        helper.waits = answer
        repository.wake()
        until { helper.asked.size == 1 }
        assertTrue(repository.ui.value.askingHelper)
        repeat(5) { repository.wake() }
        until { packets.get() == 6 }
        // The widget's tap gets the answer to the question that is out.
        val tap = async(Dispatchers.Default) { repository.wakeOnce() }
        until { packets.get() == 7 }
        delay(100)
        assertEquals(1, helper.asked.size)
        answer.countDown()
        assertEquals(OnceResult.Done, tap.await())
        until { repository.ui.value.phase == Phase.Waking && !repository.ui.value.askingHelper }
        assertEquals(1, helper.asked.size)
        assertTrue(problems.isEmpty())
        // It is over: a new press is a new question.
        repository.wake()
        until { helper.asked.size == 2 }
    }

    @Test
    fun a_pc_removed_meanwhile_is_not_waited_for() = test { repository ->
        val answer = CountDownLatch(1)
        helper.waits = answer
        repository.wake()
        until { helper.asked.size == 1 }
        repository.forget()
        answer.countDown()
        delay(200)
        assertEquals(LinkUi(), repository.ui.value)
    }

    @Test
    fun the_widget_says_so_before_its_time_is_over() = test { repository ->
        helper.waits = CountDownLatch(1)
        val start = System.nanoTime()
        assertEquals(OnceResult.NoHelper, repository.wakeOnce())
        val took = (System.nanoTime() - start) / 1_000_000
        // A broadcast is given back after 8 s.
        assertTrue("$took ms", took in 6_000..7_800)
        assertTrue("${helper.asked}", helper.asked.single() in 6_000L..7_000L)
    }

    @Test
    fun the_widgets_words() {
        val wake = WidgetButton.Wake
        assertEquals(
            "Your other computer can't be reached. Is Tailscale on?",
            widgetMessage(wake, OnceResult.NoHelper, "My-PC"),
        )
        assertEquals("Other PC: no answer", widgetNote(wake, OnceResult.NoHelper))
        assertEquals("No answer", smallNote(wake, OnceResult.NoHelper))
        assertTrue("Settings" in widgetMessage(wake, OnceResult.NotHome, "My-PC")!!)
    }

    @Test
    fun the_home_screen_shows_that_it_is_asking() {
        fun ui(phase: Phase, asking: Boolean) = homeUi(LinkUi(phase, "My-PC", askingHelper = asking))
        for (phase in listOf(Phase.Off, Phase.NoAway, Phase.WrongPc, Phase.Waking)) {
            assertEquals("Asking your other computer…", ui(phase, true).status)
            assertEquals(WakeStyle.Quiet, ui(phase, true).wake)
            assertEquals(WakeStyle.Solid, ui(phase, false).wake)
        }
        // The PC came by itself, or something else is the matter.
        assertEquals("On", ui(Phase.Online, true).status)
        assertEquals("No network", ui(Phase.NoNetwork, true).status)
        assertEquals(WakeStyle.Disabled, ui(Phase.NoNetwork, true).wake)
    }

    @Test
    fun the_address_is_kept_with_the_pairing() {
        val store = PcStore(folder.newFolder(), FlipBox())
        assertEquals("", store.wakeHelper())
        store.saveWakeHelper("laptop")
        assertEquals("laptop", store.wakeHelper())
        store.savePaired("{}")
        assertEquals("laptop", store.wakeHelper())
        store.clear()
        assertFalse(store.wakeHelper().isNotEmpty())
    }
}

/** Calls that no test here makes. */
private object Unused : Link {
    override fun newIdentity() = error("unused")
    override fun pair(identity: ByteArray, qr: String, phoneName: String) = error("unused")
    override fun open(identity: ByteArray, record: String) = error("unused")
    override fun state(handle: Long) = error("unused")
    override fun run(handle: Long, command: String) = error("unused")
    override fun input(handle: Long, events: String) = error("unused")
    override fun stats(handle: Long) = error("unused")
    override fun waitRing(handle: Long, secs: Int, seen: Long) = error("unused")
    override fun mediaReport(handle: Long, media: String) = error("unused")
    override fun mediaWait(handle: Long, secs: Int) = error("unused")
    override fun mixerWait(handle: Long, secs: Int, seen: Long) = error("unused")
    override fun apps(handle: Long, seen: Long) = error("unused")
    override fun appIcons(handle: Long, ids: String) = error("unused")
    override fun close(handle: Long) = Unit
    override fun cut(handle: Long) = Unit
    override fun wake(record: String) = error("unused")
}
