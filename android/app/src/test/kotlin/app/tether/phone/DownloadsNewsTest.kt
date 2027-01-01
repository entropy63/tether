package app.tether.phone

import android.app.Notification
import android.app.NotificationManager
import androidx.test.core.app.ApplicationProvider
import app.tether.phone.clip.Notices
import app.tether.phone.find.LinkRingPort
import app.tether.phone.find.RingLoop
import app.tether.phone.find.RingTarget
import app.tether.phone.link.Link
import java.lang.reflect.Proxy
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf

/** "A download has finished": on the connection that waits to be called anyway. */
@RunWith(RobolectricTestRunner::class)
class DownloadsNewsTest {
    private val calls = CopyOnWriteArrayList<String>()
    private val answers = LinkedBlockingQueue<String>()
    private val gone = CopyOnWriteArrayList<Long>()
    @Volatile private var state = """{"ok":{"downloads":true}}"""
    @Volatile private var wanted = true
    @Volatile private var pause: Boolean? = null
    private val finished = CopyOnWriteArrayList<Int>()

    private val link = Proxy.newProxyInstance(Link::class.java.classLoader, arrayOf(Link::class.java)) { _, method, args ->
        when (method.name) {
            "open" -> """{"ok":{"handle":${calls.count { it == "open" } + 1},"record":{}}}""".also { calls += "open" }
            "state" -> state.also { calls += "state" }
            "close" -> null.also { calls += "close" }
            // As the real one: the call that is blocked on it ends.
            "cut" -> null.also {
                calls += "cut ${args[0]}"
                gone += args[0] as Long
            }
            "waitRing", "waitWatching", "waitAll" -> {
                calls += method.name + args.drop(1).joinToString(" ", " ")
                val end = System.currentTimeMillis() + 10_000
                var said: String? = null
                while (said == null && args[0] !in gone && System.currentTimeMillis() < end) said = answers.poll(2, TimeUnit.MILLISECONDS)
                said ?: """{"error":"unreachable"}"""
            }
            else -> error(method.name)
        }
    } as Link

    private val loop = RingLoop(
        LinkRingPort(link), target = { RingTarget(byteArrayOf(1), "record") }, stamp = { "one" }, seen = { 7 }, ring = {},
        pauses = longArrayOf(10), soonMs = 5, pause = { pause }, news = { wanted }, finished = { finished += it },
    )

    @After
    fun stop() {
        loop.stop()
        repeat(3) { answers += """{"error":"unreachable"}""" }
    }

    private fun waits() = calls.filter { it.startsWith("wait") }
    private fun until(count: Int) {
        val end = System.currentTimeMillis() + 5_000
        while (waits().size < count) {
            check(System.currentTimeMillis() < end) { "not reached: ${calls.toList()}" }
            Thread.sleep(3)
        }
    }

    @Test
    fun the_mark_is_kept_also_over_a_new_connection() {
        loop.start()
        until(1)
        answers += """{"ok":{"ring":null,"paused":false,"downloads":{"mark":50,"count":0}}}"""
        until(2)
        answers += """{"error":"unreachable"}"""
        until(3)
        answers += """{"ok":{"ring":null,"paused":false,"downloads":{"mark":53,"count":3}}}"""
        until(4)
        assertEquals(listOf(0, 50, 50, 53).map { "waitAll 120 7 -1 $it -1 0 []" }, waits())
        assertEquals(listOf(3), finished.toList())
        assertEquals("once for each connection", 2, calls.count { it == "state" })
    }

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 5_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "$what: ${calls.toList()}" }
            Thread.sleep(3)
        }
    }

    /** One wait for the ringing, the pause and the downloads: stopping hangs up whichever it is. */
    @Test
    fun stopping_ends_each_kind_of_wait_at_once() {
        for ((news, paused, wait) in listOf(
            Triple(false, null, "waitRing 120 7"),
            Triple(false, true, "waitWatching 120 7 true"),
            Triple(true, true, "waitAll 120 7 1 0 -1 0 []"),
        )) {
            calls.clear()
            gone.clear()
            wanted = news
            pause = paused
            loop.start()
            until(1)
            assertEquals(wait, waits().single())
            loop.stop()
            until("hung up") { "close" in calls }
            assertEquals(listOf("cut 1", "close"), calls.takeLast(2))
            Thread.sleep(30)
            assertEquals("nothing is asked any more", "close", calls.last())
        }
        assertTrue(finished.isEmpty())
    }

    /** What finished while Tether was stopped or sync was off is not told when it is back; over a new network it is. */
    @Test
    fun stopped_it_counts_anew_and_restarted_it_goes_on() {
        loop.start()
        until(1)
        answers += """{"ok":{"ring":null,"paused":false,"downloads":{"mark":50,"count":0}}}"""
        until(2)
        loop.restart()
        until(3)
        until("the old one is gone") { "close" in calls }
        loop.stop()
        until("so is this") { calls.count { it == "close" } == 2 }
        loop.start()
        until(4)
        assertEquals(listOf(0, 50, 50, 0).map { "waitAll 120 7 -1 $it -1 0 []" }, waits())
    }

    @Test
    fun not_wanted_it_is_as_before() {
        wanted = false
        loop.start()
        until(1)
        pause = true
        answers += """{"ok":{"ring":null,"paused":true}}"""
        until(2)
        assertEquals(listOf("open", "waitRing 120 7", "waitWatching 120 7 true"), calls.toList())
    }

    @Test
    fun a_pc_that_has_become_older_is_not_asked() {
        state = """{"ok":{"volume":4}}"""
        loop.start()
        until(1)
        answers += """{"ok":{"ring":null,"paused":true}}"""
        until(2)
        assertEquals(listOf("open", "state", "waitRing 120 7", "waitRing 120 7"), calls.toList())
    }

    @Test
    fun switched_off_on_the_pc_every_second_wait_is_a_plain_long_one() {
        val slow = RingLoop(
            LinkRingPort(link), target = { RingTarget(byteArrayOf(1), "record") }, stamp = { "one" }, seen = { 7 }, ring = {},
            soonMs = 200, news = { true }, finished = { finished += it },
        )
        // An answer is there before it is asked for: at once.
        answers += """{"ok":{"ring":null,"paused":null,"downloads":null}}"""
        slow.start()
        until(2)
        Thread.sleep(600)
        // The plain one is held for its two minutes, and nothing more is asked meanwhile.
        assertEquals(listOf("waitAll 120 7 -1 0 -1 0 []", "waitRing 120 7"), waits())
        slow.stop()
        answers += """{"error":"unreachable"}"""
    }

    /** Ten "seconds" of 50 ms each: at most one ask in each of them. */
    @Test
    fun an_answer_that_brings_nothing_at_once_does_not_make_it_spin() {
        val slow = RingLoop(
            LinkRingPort(link), target = { RingTarget(byteArrayOf(1), "record") }, stamp = { "one" }, seen = { 7 }, ring = {},
            soonMs = 50, news = { true }, finished = { finished += it },
        )
        repeat(500) { answers += """{"ok":{"ring":null,"paused":null,"downloads":null}}""" }
        val began = System.nanoTime()
        slow.start()
        Thread.sleep(500)
        val asked = waits().size
        val seconds = (System.nanoTime() - began) / 50_000_000
        slow.stop()
        answers.clear()
        assertTrue("$asked asks in $seconds", asked in 2..seconds.toInt() + 1)
        assertTrue(finished.isEmpty())
    }

    @Test
    fun the_notice_names_nothing_and_the_later_one_takes_its_place() {
        val app = ApplicationProvider.getApplicationContext<TetherApp>()
        val shown = shadowOf(app.getSystemService(NotificationManager::class.java))
        shown.setNotificationsEnabled(true)
        val notices = Notices(app)
        fun title() = shown.allNotifications.single().extras.getCharSequence(Notification.EXTRA_TITLE).toString()
        notices.downloads(1, "My-PC")
        assertEquals("A download has finished on My-PC", title())
        notices.downloads(3, "My-PC")
        assertEquals("3 downloads have finished on My-PC", title())
        val notice = shown.allNotifications.single()
        assertEquals("downloads", notice.channelId)
        assertTrue(Notices.asksForDownloads(shadowOf(notice.contentIntent).savedIntent))
        notices.cancelDownloads()
        assertTrue(shown.allNotifications.isEmpty())
    }
}
