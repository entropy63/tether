package app.tether.phone

import android.net.ConnectivityManager
import android.os.Looper
import app.tether.phone.clip.ClipboardEngine
import app.tether.phone.clip.SyncStatus
import app.tether.phone.link.Phase
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import java.util.TreeMap

/**
 * What the app costs with one PC: its connections, threads and watches over the network, counted.
 * The numbers were taken from phone 0.18.0, which knew one PC only.
 */
@RunWith(RobolectricTestRunner::class)
class OnePcTest {
    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private val pcs = PretendPcs()
    private val before = Thread.getAllStackTraces().keys
    private lateinit var engine: ClipboardEngine

    @Before
    fun paired() {
        app.atHome()
        app.pairedWith(recordOf("ab"), pcs.link, byteArrayOf(1, 2, 3))
        engine = ClipboardEngine(app, FlipBox(), pcs.clip)
        app.put("clipboard", engine)
    }

    @After
    fun end() {
        app.pcs.setVisible(false)
        engine.serviceStopped()
        pcs.end()
    }

    private fun threads() = (Thread.getAllStackTraces().keys - before)
        .filter { it.isAlive && it.name.startsWith("tether-") }.groupingBy { it.name }.eachCount().let(::TreeMap).toString()

    private fun talks() = pcs.talks().map { it.asked.sorted().joinToString("+") }.sorted()

    private fun watches() = shadowOf(app.getSystemService(ConnectivityManager::class.java)).networkCallbacks.size

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 15_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what; ${talks()} ${threads()} ${pcs.said}" }
            shadowOf(Looper.getMainLooper()).idle()
            Thread.sleep(5)
        }
    }

    /** Long enough for something that is one too many. */
    private fun meanwhile() = repeat(60) {
        shadowOf(Looper.getMainLooper()).idle()
        Thread.sleep(5)
    }

    @Test
    fun with_one_pc_there_are_as_many_connections_and_threads_as_ever() {
        assertEquals("{}", threads())
        assertEquals(0, watches())

        // Only the app on the screen.
        app.pcs.setVisible(true)
        until("online") { app.repository.ui.value.phase == Phase.Online }
        meanwhile()
        assertEquals(listOf("state"), talks())
        assertEquals(2, watches())

        // And sync, with everything that hangs on it.
        engine.serviceStarted()
        until("synced") { engine.status.value == SyncStatus.Synced }
        until("all wait") { talks().size >= 5 }
        meanwhile()
        assertEquals(WITH_SYNC, talks())
        assertEquals(THREADS, threads())
        assertEquals(6, watches())
        assertEquals(WITH_SYNC.size, pcs.said.count { it == "open ab" })

        // The app put away: sync stays.
        app.pcs.setVisible(false)
        until("one fewer") { talks().size == WITH_SYNC.size - 1 }
        assertEquals(4, watches())

        engine.serviceStopped()
        until("nothing") { talks().isEmpty() && threads() == "{}" }
        assertEquals(0, watches())
    }

    private companion object {
        val WITH_SYNC = listOf("news", "report+sound+state", "ring", "state", "sync")
        const val THREADS =
            "{tether-clip-sync=1, tether-clip-wait=1, tether-ring-wait=1, tether-sound-report=1, tether-sound-wait=1}"
    }
}
