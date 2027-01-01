package app.tether.phone

import app.tether.phone.find.CameraWait
import app.tether.phone.find.PcTargets
import app.tether.phone.find.PcWait
import app.tether.phone.find.PcWait.User.Camera
import app.tether.phone.find.PcWait.User.Sync
import app.tether.phone.find.RingLoop
import app.tether.phone.find.RingTarget
import app.tether.phone.link.Answer
import app.tether.phone.link.CameraCall
import app.tether.phone.link.CameraReady
import app.tether.phone.link.DownloadsMark
import app.tether.phone.link.Network
import app.tether.phone.link.WokenAll
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import app.tether.phone.data.PcStore
import java.util.concurrent.CopyOnWriteArrayList

/** One waiting connection for sync and the camera, with a pretend PC at its end. */
class PcWaitTest {
    private val port = FakeRingPort()
    private val network = object : Network {
        var changed: (() -> Unit)? = null
        override fun useWifi() = true
        override fun watch(onChange: () -> Unit) {
            changed = onChange
        }
        override fun stopWatching() {
            changed = null
        }
    }
    private val camera = object : CameraWait {
        @Volatile var ready: CameraReady? = null
        @Volatile var press = 0L
        val calls = CopyOnWriteArrayList<Long>()
        val told = CopyOnWriteArrayList<Long>()
        override fun ready() = ready
        override fun pressed() = press
        @Volatile var side: Boolean? = null
        override fun side() = side
        override fun sideTold(front: Boolean) {
            side = null
        }
        override fun told(press: Long) {
            told.add(press)
            if (this.press == press) this.press = 0
        }
        override fun called(call: CameraCall) {
            calls.add(call.call)
            ready = ready?.copy(seen = call.call)
        }
    }
    @Volatile private var syncThere = true
    @Volatile private var atHome = true
    private val soon = mutableListOf<() -> Unit>()
    /** The person wants to hear of finished downloads. */
    @Volatile private var news = false
    private val finished = CopyOnWriteArrayList<Int>()

    private val wait = PcWait(
        network,
        sync = { if (syncThere) RingTarget(byteArrayOf(1), "record") else null },
        camera = { if (atHome) RingTarget(byteArrayOf(1), "record", home = true) else null },
        later = { _, what -> soon.add(what) },
    ) {
        RingLoop(
            port, it::target, stamp = { "pc" }, seen = { 0 }, ring = {},
            pauses = longArrayOf(20, 60_000), soonMs = 60_000, camera = camera,
            news = { news && it.holds(Sync) }, finished = { count -> finished.add(count) },
        )
    }

    @After
    fun stop() {
        wait.release(Sync)
        wait.release(Camera)
        port.answers.add(Answer.Ok(null))
    }

    private fun until(what: () -> Boolean) {
        val end = System.currentTimeMillis() + 5_000
        while (!what()) {
            check(System.currentTimeMillis() < end) { "not reached" }
            Thread.sleep(5)
        }
    }

    private fun answer(call: CameraCall?) = port.allAnswers.add(Answer.Ok(WokenAll(null, null, call)))

    @Test
    fun nobody_needs_it_and_nothing_waits() {
        assertFalse(wait.held)
        wait.poke()
        wait.restart()
        wait.pairingChanged()
        Thread.sleep(50)
        assertTrue(port.opened.isEmpty())
        assertNull(network.changed)
    }

    @Test
    fun one_connection_for_both() {
        wait.hold(Sync)
        wait.hold(Camera)
        until { port.asked.size == 1 }
        wait.release(Sync)
        Thread.sleep(50)
        assertEquals(1, port.opened.size)
        assertTrue(wait.held)
        assertNotNull(network.changed)
        wait.release(Camera)
        assertFalse(wait.held)
        assertNull(network.changed)
        // The PC hears of the end at once, not after the two minutes of the wait.
        assertEquals(listOf(1L), port.cuts.toList())
    }

    @Test
    fun twice_held_is_once_released() {
        wait.hold(Camera)
        wait.hold(Camera)
        wait.release(Camera)
        wait.release(Camera)
        assertFalse(wait.held)
    }

    @Test
    fun the_camera_alone_waits_at_home_only() {
        atHome = false
        wait.hold(Sync)
        wait.hold(Camera)
        until { port.asked.size == 1 }
        assertTrue(port.home.isEmpty())
        // Sync could wait from here, the camera cannot.
        wait.release(Sync)
        assertEquals(listOf(1L), port.cuts.toList())
        Thread.sleep(50)
        assertEquals(1, port.opened.size)
        atHome = true
        network.changed!!()
        until { port.opened.size == 2 }
        assertEquals(listOf(2L), port.home.toList())
    }

    @Test
    fun a_network_change_makes_one_new_wait_and_looks_once_more() {
        wait.hold(Camera)
        until { port.asked.size == 1 }
        network.changed!!()
        until { port.asked.size == 2 }
        assertEquals(2, port.opened.size)
        assertEquals(listOf(1L), port.cuts.toList())
        // The Wi-Fi has its address only a moment after it is there.
        assertEquals(1, soon.size)
    }

    @Test
    fun without_the_camera_the_wire_is_as_before() {
        port.camera = true
        wait.hold(Sync)
        until { port.asked.size == 1 }
        assertTrue(port.all.isEmpty())
        assertTrue(port.askedKnows.isEmpty())
    }

    @Test
    fun an_older_pc_hears_nothing_of_a_camera() {
        camera.ready = CameraReady(true, 0)
        camera.press = 1
        wait.hold(Camera)
        until { port.asked.size == 1 }
        assertTrue(port.all.isEmpty())
        assertTrue(camera.told.isEmpty())
    }

    @Test
    fun switched_off_with_an_older_pc_there_is_nobody_to_tell() {
        camera.ready = CameraReady(false, 0)
        camera.press = 2
        wait.hold(Camera)
        until { camera.told.toList() == listOf(2L) }
        assertTrue(port.all.isEmpty())
    }

    @Test
    fun a_call_reaches_the_camera_and_is_asked_past_at_once() {
        port.camera = true
        camera.ready = CameraReady(true, 0)
        wait.hold(Camera)
        answer(CameraCall(7))
        // Quick answers are slowed down by a minute here, a call is not.
        until { port.all.size == 2 }
        assertEquals(listOf(0L, 7L), port.all.map { it.camera!!.seen })
        answer(CameraCall(0))
        until { port.all.size == 3 }
        assertEquals(listOf(7L, 0L), camera.calls.toList())
        assertEquals(1, port.opened.size)
        assertEquals("asked once for each connection", 1, port.askedKnows.size)
    }

    @Test
    fun the_same_call_at_once_again_is_not_asked_in_a_loop() {
        port.camera = true
        camera.ready = CameraReady(true, 7)
        repeat(5) { answer(CameraCall(7)) }
        wait.hold(Camera)
        until { port.all.size == 1 }
        Thread.sleep(100)
        assertEquals(1, port.all.size)
        assertTrue(camera.calls.isEmpty())
    }

    @Test
    fun turned_on_the_pc_sees_it_off_first() {
        port.camera = true
        camera.ready = CameraReady(true, 0)
        camera.press = 3
        wait.hold(Camera)
        until { port.all.size == 2 }
        assertEquals(
            listOf(
                FakeRingPort.All(0, null, CameraReady(false, 0)),
                FakeRingPort.All(120, null, CameraReady(true, 0)),
            ),
            port.all.toList(),
        )
        assertEquals(listOf(3L), camera.told.toList())
    }

    @Test
    fun a_side_chosen_meanwhile_is_told_before_the_wait() {
        port.camera = true
        camera.ready = CameraReady(true, 0)
        camera.side = false
        wait.hold(Camera)
        until { port.all.size == 1 }
        assertEquals(listOf(false), port.sides.toList())
        assertEquals(null, camera.side)
    }

    /** A PC may have downloads, a use for the camera, both or neither: each hears only of what it knows. */
    @Test
    fun one_wait_says_what_the_pc_knows_and_no_more() {
        news = true
        camera.ready = CameraReady(true, 0)
        for ((downloads, cameras) in listOf(true to true, true to false, false to true, false to false)) {
            port.downloads = downloads
            port.camera = cameras
            val before = port.all.size + port.asked.size
            if (wait.held) wait.restart() else wait.hold(Sync)
            until { port.all.size + port.asked.size == before + 1 }
            if (!downloads && !cameras) {
                assertEquals("letter for letter as before", 1, port.asked.size)
            } else {
                val said = FakeRingPort.All(120, null, CameraReady(true, 0).takeIf { cameras }, 0L.takeIf { downloads })
                assertEquals(said, port.all.last())
            }
        }
        assertEquals("one look at the PC for both", port.opened.size, port.askedKnows.size)
    }

    @Test
    fun a_call_and_a_finished_download_come_over_the_same_wait() {
        news = true
        port.downloads = true
        port.camera = true
        camera.ready = CameraReady(true, 0)
        wait.hold(Sync)
        wait.hold(Camera)
        port.allAnswers.add(Answer.Ok(WokenAll(null, null, CameraCall(7), DownloadsMark(50, 2))))
        until { port.all.size == 2 }
        assertEquals(listOf(7L) to listOf(2), camera.calls.toList() to finished.toList())
        // Each goes on from its own number.
        assertEquals(FakeRingPort.All(120, null, CameraReady(true, 7), 50), port.all.last())
        assertEquals(1, port.opened.size)
        wait.release(Camera)
        wait.release(Sync)
        assertEquals("whatever it waits for, it is hung up", listOf(1L), port.cuts.toList())
    }

    @Test
    fun sync_that_comes_later_is_heard_of_at_once() {
        news = true
        port.downloads = true
        port.camera = true
        camera.ready = CameraReady(true, 0)
        wait.hold(Camera)
        until { port.all.size == 1 }
        assertNull("without sync no notice of a download", port.all.last().mark)
        wait.hold(Sync)
        until { port.all.size == 2 }
        assertEquals(0L, port.all.last().mark)
    }

    @Test
    fun the_switch_makes_a_new_wait() {
        port.camera = true
        camera.ready = CameraReady(true, 0)
        wait.hold(Camera)
        until { port.all.size == 1 }
        camera.ready = CameraReady(false, 0)
        camera.press = 4
        wait.restart()
        until { port.all.size == 3 }
        assertEquals(listOf(1L), port.cuts.toList())
        assertEquals(listOf(true, false, false), port.all.map { it.camera!!.on })
        assertEquals(listOf(120, 0, 120), port.all.map { it.secs })
    }
}

/** Where may be waited, on a pretend network. */
@RunWith(RobolectricTestRunner::class)
class PcTargetsTest {
    @get:Rule val folder = TemporaryFolder()
    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private var metered = false
    private var near = true
    private var online = true

    private fun targets(): PcTargets {
        val pcs = PcStore(folder.newFolder(), FlipBox())
        pcs.saveIdentity(byteArrayOf(1))
        pcs.savePaired("""{"pc":"ab","name":"My-PC","addresses":["192.168.1.10"]}""")
        return PcTargets(app, pcs, object : Network {
            override fun useWifi() = true
            override fun online() = online
            override fun metered() = metered
            override fun near(addresses: List<String>) = near.also { assertEquals(listOf("192.168.1.10"), addresses) }
            override fun watch(onChange: () -> Unit) = Unit
            override fun stopWatching() = Unit
        })
    }

    @Test
    fun with_sync_off_it_waits_only_at_home_on_a_free_network() {
        org.robolectric.Shadows.shadowOf(app).grantPermissions("android.permission.ACCESS_LOCAL_NETWORK")
        val targets = targets()
        app.settings.setSync(false)
        assertNull(targets.sync())
        assertTrue(targets.camera()!!.home)
        metered = true
        assertNull(targets.camera())
        metered = false
        near = false
        assertNull(targets.camera())
        near = true
        online = false
        assertNull(targets.camera())
    }

    @Test
    fun sync_waits_as_before() {
        org.robolectric.Shadows.shadowOf(app).grantPermissions("android.permission.ACCESS_LOCAL_NETWORK")
        val targets = targets()
        near = false
        assertFalse(targets.sync()!!.home)
    }
}
