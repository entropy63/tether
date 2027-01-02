package app.tether.phone

import androidx.compose.ui.graphics.ImageBitmap
import app.tether.phone.apps.AppShelf
import app.tether.phone.apps.AppsFeed
import app.tether.phone.apps.AppsPort
import app.tether.phone.apps.Said
import app.tether.phone.data.PcStore
import app.tether.phone.data.pcIdOfFingerprint
import app.tether.phone.link.Answer
import app.tether.phone.link.LinkCode
import app.tether.phone.link.PcApp
import app.tether.phone.link.PcApps
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

private fun app(n: Int, stamp: Long = 1) = PcApp("%016x".format(n), "App $n", stamp)

private val PcApp.png get() = pngHead(96, 96, 40 + (stamp % 100).toInt())

/** A PC with [apps]; it says "nothing changed" by the number of its list, as the real one. */
private class FakeAppsPc(var apps: PcApps) : AppsPort {
    var opened = 0L
    val cut = mutableListOf<Long>()
    val seen = mutableListOf<Long>()
    val batches = mutableListOf<List<String>>()
    /** Icons in one answer. */
    var fit = 12
    val without = mutableSetOf<String>()
    var down: LinkCode? = null
    /** Connections the PC has ended by itself. */
    val ended = mutableSetOf<Long>()
    /** The apps it was told to open, and on which connection. */
    val told = mutableListOf<Pair<Long, String>>()
    /** What it says to that. */
    var says: Answer<Unit> = Answer.Ok(Unit)
    /** Every call in its order. */
    val calls = mutableListOf<String>()
    /** Happens while icons are on their way. */
    var meanwhile: () -> Unit = {}

    private fun <T> on(handle: Long, answer: () -> T): Answer<T> =
        down?.let { Answer.Error(it) }
            ?: if (handle in cut || handle in ended) Answer.Error(LinkCode.Unreachable) else Answer.Ok(answer())

    override fun open(): Answer<Long> {
        opened++
        calls += "connect"
        return down?.let { Answer.Error(it) } ?: Answer.Ok(opened)
    }
    override fun list(handle: Long, seen: Long): Answer<PcApps?> {
        this.seen += seen
        calls += "list"
        return on(handle) { apps.takeIf { it.rev != seen } }
    }
    override fun icons(handle: Long, ids: List<String>): Answer<Map<String, ByteArray?>> {
        batches += ids
        calls += "icons"
        meanwhile.also { meanwhile = {} }()
        return on(handle) {
            ids.take(fit).associateWith { id -> apps.apps.firstOrNull { it.id == id && id !in without }?.png }
        }
    }
    override fun openApp(handle: Long, id: String): Answer<Unit> {
        calls += "open"
        told += handle to id
        return on(handle) { }.let { if (it is Answer.Ok) says else it }
    }
    override fun cut(handle: Long) {
        cut += handle
        calls += "cut"
    }
}

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class AppsFeedTest {
    @get:Rule val folder = TemporaryFolder()

    private val pc = FakeAppsPc(PcApps(7, (1..40).map(::app)))
    private val store by lazy {
        PcStore(folder.newFolder("pc"), FlipBox()).apply { savePaired("""{"pc":"ab","name":"My-PC"}""") }
    }
    private val shelf by lazy { AppShelf(folder.newFolder("kept"), folder.newFolder("cache")) { listOf(id) } }
    private val id = pcIdOfFingerprint("ab")

    private fun TestScope.feed() = AppsFeed(
        pc, shelf, id, scope = backgroundScope, io = StandardTestDispatcher(testScheduler),
        clock = { testScheduler.currentTime }, decode = { ImageBitmap(1, 1) },
    )

    private fun ids(range: IntRange) = range.map { app(it).id }

    @Test
    fun nothing_is_asked_before_the_page_opens_and_nothing_after_it_closes() = runTest {
        val feed = feed()
        feed.want(ids(1..8))
        advanceTimeBy(600_000)
        assertEquals(0L, pc.opened)

        feed.start(online = true)
        runCurrent()
        assertEquals(pc.apps.apps, feed.ui.value.apps)
        assertEquals(1L, pc.opened)
        assertEquals(listOf(0L), pc.seen)
        assertEquals(listOf(ids(1..8)), pc.batches)
        // Open, with nothing more to ask: it does not ask again.
        advanceTimeBy(600_000)
        assertEquals(1 to 1, pc.seen.size to pc.batches.size)
        assertEquals(emptyList<Long>(), pc.cut)

        feed.stop()
        runCurrent()
        assertEquals(listOf(1L), pc.cut.distinct())
        feed.want(ids(9..20))
        feed.refresh()
        advanceTimeBy(600_000)
        assertEquals(1L, pc.opened)
        assertEquals(1 to 1, pc.seen.size to pc.batches.size)
    }

    @Test
    fun closed_while_the_pc_is_silent_the_connection_is_cut_at_once() {
        val asked = CountDownLatch(1)
        val cut = CountDownLatch(1)
        val silent = object : AppsPort {
            override fun open() = Answer.Ok(1L)
            override fun list(handle: Long, seen: Long): Answer<PcApps?> {
                asked.countDown()
                cut.await(20, TimeUnit.SECONDS)
                return Answer.Error(LinkCode.Unreachable)
            }
            override fun icons(handle: Long, ids: List<String>) = error("not asked")
            override fun openApp(handle: Long, id: String) = error("not asked")
            override fun cut(handle: Long) = cut.countDown()
        }
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val feed = AppsFeed(silent, shelf, id, scope, Dispatchers.IO, { 0 }, { null })
        feed.start(online = true)
        assertTrue(asked.await(10, TimeUnit.SECONDS))
        feed.stop()
        assertTrue(cut.await(10, TimeUnit.SECONDS))
        scope.cancel()
    }

    @Test
    fun the_kept_list_comes_first_and_the_pc_is_asked_for_what_changed() = runTest {
        shelf.saveList(id, pc.apps)
        shelf.saveIcons(id, mapOf(app(1) to app(1).png))
        val feed = feed()
        // The PC is not reached: what the phone has, and no connection.
        feed.want(ids(1..2))
        feed.start(online = false)
        runCurrent()
        assertEquals(pc.apps.apps, feed.ui.value.apps)
        assertEquals(setOf(app(1).id), feed.ui.value.icons.keys)
        assertEquals(0L, pc.opened)

        feed.stop()
        feed.start(online = true)
        runCurrent()
        assertEquals(listOf(7L), pc.seen)
        assertEquals("only the icon it does not have", listOf(ids(2..2)), pc.batches)

        // A new app, and another icon for one of the old: only that icon is asked for.
        pc.apps = PcApps(8, listOf(app(1, stamp = 2)) + pc.apps.apps.drop(1) + app(99))
        val old = feed.ui.value.icons
        feed.refresh()
        runCurrent()
        assertEquals(listOf(7L, 7L), pc.seen)
        assertEquals(pc.apps.apps, feed.ui.value.apps)
        assertEquals(ids(1..1), pc.batches.last())
        assertEquals(2L, feed.ui.value.icons[app(1).id]?.stamp)
        assertTrue(old[app(2).id] === feed.ui.value.icons[app(2).id])
        assertEquals(pc.apps, shelf.list(id))
    }

    @Test
    fun icons_come_12_at_a_time_and_the_rest_of_an_answer_is_asked_for_again() = runTest {
        pc.fit = 5
        val feed = feed()
        feed.want(ids(1..14))
        feed.start(online = true)
        runCurrent()
        assertEquals(listOf(ids(1..12), ids(6..14), ids(11..14)), pc.batches)
        assertEquals(ids(1..14).toSet(), feed.ui.value.icons.keys)
        // All of them are on the phone now: another opening asks for none.
        feed.stop()
        val next = feed()
        next.want(ids(1..14))
        next.start(online = true)
        runCurrent()
        assertEquals(3, pc.batches.size)
        assertEquals(14, next.ui.value.icons.size)
    }

    @Test
    fun what_scrolled_past_is_not_asked_for() = runTest {
        val feed = feed()
        feed.start(online = true)
        for (row in 1..30 step 4) feed.want(ids(row..row + 3))
        runCurrent()
        assertEquals(listOf(ids(29..32)), pc.batches)
    }

    @Test
    fun an_app_without_a_picture_is_asked_about_once() = runTest {
        pc.without += app(2).id
        val feed = feed()
        feed.want(ids(1..3))
        feed.start(online = true)
        runCurrent()
        feed.want(ids(2..4))
        runCurrent()
        assertEquals(listOf(ids(1..3), ids(4..4)), pc.batches)
        assertNull(feed.ui.value.icons[app(2).id])
    }

    @Test
    fun an_icon_the_pc_was_too_slow_for_is_asked_for_again_at_the_next_visit() = runTest {
        pc.without += app(2).id
        val feed = feed()
        feed.want(ids(1..3))
        feed.start(online = true)
        runCurrent()
        // The same page, back from the background: it does not ask again.
        feed.stop()
        feed.start(online = true)
        runCurrent()
        assertEquals(listOf(ids(1..3)), pc.batches)
        feed.stop()
        runCurrent()

        pc.without.clear()
        val next = feed()
        next.want(ids(1..3))
        next.start(online = true)
        runCurrent()
        assertEquals(listOf(ids(1..3), ids(2..2)), pc.batches)
        assertNotNull(next.ui.value.icons[app(2).id])
    }

    @Test
    fun a_connection_the_pc_ended_is_made_anew_without_a_word() = runTest {
        val feed = feed()
        feed.start(online = true)
        runCurrent()
        pc.ended += 1
        feed.want(ids(1..4))
        runCurrent()
        assertEquals(2L, pc.opened)
        assertEquals(4, feed.ui.value.icons.size)
        assertEquals(false, feed.ui.value.lost)
    }

    @Test
    fun a_pc_that_does_not_answer_is_asked_again_ever_more_slowly() = runTest {
        pc.down = LinkCode.Unreachable
        val feed = feed()
        feed.start(online = true)
        runCurrent()
        assertTrue(feed.ui.value.lost)
        assertNull(feed.ui.value.apps)
        advanceTimeBy(120_000)
        assertTrue("${pc.opened} tries", pc.opened in 4..8)
        pc.down = null
        advanceTimeBy(31_000)
        assertEquals(pc.apps.apps, feed.ui.value.apps)
        assertEquals(false, feed.ui.value.lost)
    }

    @Test
    fun icons_that_never_come_do_not_keep_the_others_waiting_for_ever() = runTest {
        val stuck = ids(1..12)
        val port = object : AppsPort by pc {
            override fun icons(handle: Long, ids: List<String>) =
                if (ids.any { it in stuck }) Answer.Error(LinkCode.Unreachable) else pc.icons(handle, ids)
        }
        val feed = AppsFeed(
            port, shelf, id, backgroundScope, StandardTestDispatcher(testScheduler),
            { testScheduler.currentTime }, { ImageBitmap(1, 1) },
        )
        feed.want(ids(1..16))
        feed.start(online = true)
        runCurrent()
        // The list is there: a missing picture is no word to the person.
        assertEquals(false, feed.ui.value.lost)
        advanceTimeBy(60_000)
        assertEquals(ids(13..16).toSet(), feed.ui.value.icons.keys)
    }

    @Test
    fun a_tap_opens_the_app_and_a_second_one_right_after_does_nothing() = runTest {
        val feed = feed()
        feed.start(online = true)
        runCurrent()
        feed.open(app(1))
        assertEquals(Said.Opening("App 1"), feed.ui.value.said?.words)
        advanceTimeBy(900)
        feed.open(app(1))
        runCurrent()
        assertEquals(listOf(1L to app(1).id), pc.told)
        advanceTimeBy(200)
        feed.open(app(1))
        runCurrent()
        assertEquals(2, pc.told.size)
        advanceTimeBy(5_000)
        assertNull("only for a moment", feed.ui.value.said)
    }

    @Test
    fun what_the_pc_says_no_to_is_said() = runTest {
        val feed = feed()
        feed.start(online = true)
        runCurrent()
        for ((code, words) in listOf(
            LinkCode.Unavailable to Said.Locked,
            LinkCode.Invalid to Said.Gone("App 1"),
            LinkCode.Failed to Said.Refused("App 1"),
            LinkCode.Unreachable to Said.NoAnswer,
            LinkCode.Protocol to Said.NoAnswer,
        )) {
            pc.says = Answer.Error(code)
            advanceTimeBy(1_001)
            feed.open(app(1))
            runCurrent()
            assertEquals(words, feed.ui.value.said?.words)
        }
        // Once more for the one that was gone, and only for that.
        assertEquals(listOf(0L, 7L), pc.seen.take(2))
    }

    @Test
    fun a_no_of_the_pc_is_no_reason_for_another_connection() = runTest {
        val feed = feed()
        feed.start(online = true)
        runCurrent()
        for (code in listOf(LinkCode.Unavailable, LinkCode.Invalid, LinkCode.Failed)) {
            pc.says = Answer.Error(code)
            advanceTimeBy(1_001)
            feed.open(app(1))
            runCurrent()
        }
        assertEquals(1L, pc.opened)
        assertEquals(emptyList<Long>(), pc.cut)
        assertEquals("once more for the one that was gone, and only for that", listOf(0L, 7L), pc.seen)
    }

    @Test
    fun an_open_goes_before_the_next_icons_and_after_those_on_their_way() = runTest {
        val feed = feed()
        feed.want(ids(1..30))
        pc.meanwhile = {
            feed.open(app(3))
            // Said at once, and not when the PC has done it.
            assertEquals(Said.Opening("App 3"), feed.ui.value.said?.words)
        }
        feed.start(online = true)
        runCurrent()
        assertEquals(listOf("connect", "list", "icons", "open", "icons", "icons"), pc.calls)
        assertEquals(listOf(1L to app(3).id), pc.told)
    }

    @Test
    fun a_connection_lost_while_the_open_waits_is_said_once_and_the_open_is_not_sent() = runTest {
        val feed = feed()
        feed.want(ids(1..30))
        pc.meanwhile = {
            feed.open(app(3))
            pc.ended += 1
        }
        feed.start(online = true)
        runCurrent()
        val said = feed.ui.value.said
        assertEquals(Said.NoAnswer, said?.words)
        // The page goes on by itself, on a new connection, and the open does not.
        assertEquals(2L, pc.opened)
        advanceTimeBy(3_000)
        assertTrue(said === feed.ui.value.said)
        advanceTimeBy(600_000)
        assertNull(feed.ui.value.said)
        assertEquals(emptyList<Pair<Long, String>>(), pc.told)
    }

    @Test
    fun an_open_without_an_answer_is_not_sent_again() = runTest {
        val feed = feed()
        feed.start(online = true)
        runCurrent()
        // It may have been done all the same.
        pc.says = Answer.Error(LinkCode.Unreachable)
        feed.open(app(3))
        runCurrent()
        assertEquals(Said.NoAnswer, feed.ui.value.said?.words)
        feed.want(ids(1..4))
        advanceTimeBy(600_000)
        assertEquals(listOf(1L to app(3).id), pc.told)
        assertEquals(2L, pc.opened)
    }

    @Test
    fun a_pc_that_cannot_be_connected_to_is_told_nothing_later() = runTest {
        pc.down = LinkCode.Unreachable
        val feed = feed()
        feed.start(online = true)
        runCurrent()
        feed.open(app(3))
        runCurrent()
        assertEquals(Said.NoAnswer, feed.ui.value.said?.words)
        pc.down = null
        advanceTimeBy(600_000)
        assertEquals(1, pc.seen.size)
        assertEquals(emptyList<Pair<Long, String>>(), pc.told)
    }

    @Test
    fun after_a_long_look_at_the_page_the_first_tap_still_opens() = runTest {
        val feed = feed()
        feed.start(online = true)
        runCurrent()
        // The PC ends a connection that was silent for 90 s, and nothing on the phone shows it.
        advanceTimeBy(100_000)
        pc.ended += 1
        feed.open(app(3))
        runCurrent()
        assertEquals(listOf(2L to app(3).id), pc.told)
        assertEquals(Said.Opening("App 3"), feed.ui.value.said?.words)
        assertEquals(listOf(1L), pc.cut)
    }

    @Test
    fun an_open_behind_icons_after_a_long_silence_is_sent_once_and_without_a_word() = runTest {
        val feed = feed()
        feed.start(online = true)
        runCurrent()
        advanceTimeBy(100_000)
        pc.ended += 1
        // A scroll and a tap in one moment, and the icons are the first to be asked for.
        feed.want(ids(1..4))
        pc.meanwhile = { feed.open(app(3)) }
        runCurrent()
        assertEquals(listOf(2L to app(3).id), pc.told)
        assertEquals(Said.Opening("App 3"), feed.ui.value.said?.words)
        assertEquals(2L, pc.opened)
        assertEquals(ids(1..4).toSet(), feed.ui.value.icons.keys)
    }

    @Test
    fun closed_right_after_a_tap_the_open_is_sent_and_then_the_connection_ends() = runTest {
        val feed = feed()
        feed.want(ids(1..30))
        pc.meanwhile = {
            feed.open(app(3))
            feed.stop()
        }
        feed.start(online = true)
        runCurrent()
        assertEquals(listOf("connect", "list", "icons", "open", "cut"), pc.calls)
        assertEquals(listOf(1L to app(3).id), pc.told)
        // Not once more for the page that opens next.
        feed.start(online = true)
        advanceTimeBy(600_000)
        assertEquals(1, pc.told.size)
    }

    @Test
    fun closed_before_there_was_a_connection_nothing_is_sent_and_nothing_said() = runTest {
        shelf.saveList(id, pc.apps)
        lateinit var feed: AppsFeed
        val port = object : AppsPort by pc {
            override fun open(): Answer<Long> {
                feed.open(app(3))
                feed.stop()
                return pc.open()
            }
        }
        feed = AppsFeed(
            port, shelf, id, backgroundScope, StandardTestDispatcher(testScheduler),
            { testScheduler.currentTime }, { ImageBitmap(1, 1) },
        )
        feed.start(online = true)
        advanceTimeBy(600_000)
        assertEquals(listOf("connect", "cut"), pc.calls)
        assertNull(feed.ui.value.said)
    }

    /** The PC takes its time over an open: real threads for the calls, and the test's clock for the rest. */
    private fun slowOpen(then: TestScope.(AppsFeed, answer: CountDownLatch, cut: CountDownLatch) -> Unit) = runTest {
        val asked = CountDownLatch(1)
        val answer = CountDownLatch(1)
        val cut = CountDownLatch(1)
        val port = object : AppsPort by pc {
            override fun openApp(handle: Long, id: String): Answer<Unit> {
                asked.countDown()
                answer.await(20, TimeUnit.SECONDS)
                return if (cut.count == 0L) Answer.Error(LinkCode.Unreachable) else Answer.Ok(Unit)
            }
            override fun cut(handle: Long) {
                cut.countDown()
                answer.countDown()
            }
        }
        val feed = AppsFeed(
            port, shelf, id, backgroundScope, Dispatchers.IO, { testScheduler.currentTime }, { ImageBitmap(1, 1) },
        )
        feed.start(online = true)
        until { feed.ui.value.apps != null }
        feed.open(app(3))
        until { asked.count == 0L }
        then(feed, answer, cut)
    }

    /** What the other threads hand back is taken up here. */
    private fun TestScope.until(met: () -> Boolean) {
        val end = System.nanoTime() + 10_000_000_000
        while (!met()) {
            check(System.nanoTime() < end) { "it did not happen" }
            Thread.sleep(1)
            runCurrent()
        }
    }

    @Test
    fun an_open_is_said_for_as_long_as_it_takes() = slowOpen { feed, answer, _ ->
        advanceTimeBy(6_000)
        assertEquals(Said.Opening("App 3"), feed.ui.value.said?.words)
        answer.countDown()
        until { feed.ui.value.said == null }
    }

    @Test
    fun a_closed_page_waits_8_seconds_for_an_open_and_no_longer() = slowOpen { feed, _, cut ->
        feed.stop()
        advanceTimeBy(7_900)
        // Time for a thread to do it, if it were to.
        Thread.sleep(50)
        assertEquals(1L, cut.count)
        advanceTimeBy(200)
        assertTrue(cut.await(10, TimeUnit.SECONDS))
        runCurrent()
        assertNull("the page is gone", feed.ui.value.said?.words as? Said.NoAnswer)
    }

    @Test
    fun a_tap_still_reaches_the_pc_when_the_page_closes_at_once() = runTest {
        val feed = feed()
        feed.start(online = true)
        runCurrent()
        feed.open(app(3))
        feed.stop()
        runCurrent()
        assertEquals(listOf(1L to app(3).id), pc.told)
    }

    @Test
    fun no_answer_is_still_said_when_the_pc_turns_out_to_be_gone() = runTest {
        val feed = feed()
        feed.start(online = true)
        runCurrent()
        pc.says = Answer.Error(LinkCode.Unreachable)
        feed.open(app(3))
        runCurrent()
        feed.stop()
        feed.start(online = false)
        runCurrent()
        assertEquals(Said.NoAnswer, feed.ui.value.said?.words)
        advanceTimeBy(4_001)
        assertNull(feed.ui.value.said)
    }

    @Test
    fun pins_stay_in_their_order_and_with_the_phone() = runTest {
        val feed = feed()
        feed.start(online = true)
        runCurrent()
        feed.pin(app(5).id, true)
        feed.pin(app(2).id, true)
        feed.pin(app(5).id, true)
        // Closed right after: it is kept all the same.
        feed.pin(app(9).id, true)
        feed.stop()
        runCurrent()
        val next = feed()
        next.start(online = false)
        runCurrent()
        assertEquals(listOf(5, 2, 9).map { app(it).id }, next.ui.value.pins)
        next.pin(app(2).id, false)
        runCurrent()
        assertEquals(listOf(5, 9).map { app(it).id }, shelf.pins(id))
    }

    @Test
    fun the_phone_does_not_hold_more_pictures_than_it_needs() = runTest {
        pc.apps = PcApps(1, (1..400).map(::app))
        val feed = feed()
        feed.start(online = true)
        for (from in 1..388 step 12) {
            feed.want(ids(from..from + 11))
            runCurrent()
        }
        assertTrue("${feed.ui.value.icons.size}", feed.ui.value.icons.size in 100..160)
        assertNotNull(feed.ui.value.icons[app(396).id])
        // Back at the top they come from the phone.
        val asked = pc.batches.size
        feed.want(ids(1..12))
        runCurrent()
        assertNotNull(feed.ui.value.icons[app(1).id])
        assertEquals(asked, pc.batches.size)
    }
}
