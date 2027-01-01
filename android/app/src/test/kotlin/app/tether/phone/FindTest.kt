package app.tether.phone

import android.app.Notification
import android.app.NotificationManager
import android.content.pm.PackageManager
import android.media.AudioManager
import android.provider.Settings
import app.tether.phone.find.AndroidRingDevice
import app.tether.phone.find.RingActivity
import app.tether.phone.find.RingDevice
import app.tether.phone.find.RingLoop
import app.tether.phone.find.RingMemory
import app.tether.phone.find.RingPort
import app.tether.phone.find.RingTarget
import app.tether.phone.find.Ringer
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.LinkCode
import app.tether.phone.link.Opened
import app.tether.phone.link.Woken
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import java.time.Duration
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

private class FakeDevice : RingDevice {
    var level = 3
    var sound = false
    var announced = 0
    var dismissed = 0
    /** Android refusing from the background, without a word. */
    var refuses = false
    val timers = mutableListOf<Pair<Long, () -> Unit>>()
    /** The one that ends the ringing. */
    val timer get() = timers.lastOrNull { it.first == Ringer.RING_FOR_MS }

    /** As if the time of every timer of this length had come. */
    fun pass(millis: Long) {
        timers.filter { it.first == millis }.forEach { timers.remove(it); it.second() }
    }

    override fun volume() = level
    override fun maxVolume() = 7
    override fun setVolume(level: Int) {
        if (!refuses) this.level = level
    }
    override fun startSound() {
        sound = true
    }
    override fun stopSound() {
        sound = false
    }
    override fun announce() {
        announced++
    }
    override fun dismiss() {
        dismissed++
    }
    override fun after(millis: Long, block: () -> Unit): () -> Unit {
        val mine = millis to block
        timers.add(mine)
        return { timers.remove(mine) }
    }
}

private class Memory : RingMemory {
    override var seen = 0L
    override var previousVolume: Int? = null
}

class RingerTest {
    private val device = FakeDevice()
    private val memory = Memory()
    private var now = 0L
    private val ringer = Ringer(device, memory) { now }

    @Test
    fun rings_at_full_volume_and_puts_it_back() {
        assertTrue(ringer.ring(1001))
        assertTrue(ringer.ringing.value)
        assertEquals(7, device.level)
        assertTrue(device.sound)
        assertEquals(1, device.announced)
        ringer.stop()
        assertFalse(ringer.ringing.value)
        assertFalse(device.sound)
        assertEquals(3, device.level)
        assertNull(memory.previousVolume)
        assertEquals(1, device.dismissed)
    }

    @Test
    fun rings_once_for_each_number_also_after_a_restart_of_the_app() {
        assertTrue(ringer.ring(1001))
        ringer.stop()
        assertFalse(ringer.ring(1001))
        assertFalse(Ringer(device, memory) { now }.ring(1001))
        assertEquals(1, device.announced)
        assertTrue(ringer.ring(1002))
        assertEquals(2, device.announced)
    }

    @Test
    fun calls_right_after_the_person_pressed_stop_are_not_rung() {
        ringer.ring(1001)
        ringer.stopByPerson()
        assertFalse(ringer.ring(1002))
        assertFalse(device.sound)
        device.pass(Ringer.QUIET_MS)
        assertTrue(ringer.ring(1003))
    }

    @Test
    fun a_pc_cannot_keep_the_phone_ringing() {
        repeat(Ringer.MOST_RINGS) {
            assertTrue(ringer.ring(it + 1L))
            ringer.stop()
        }
        assertFalse(ringer.ring(100))
        // Also when the phone slept through those ten minutes.
        now += Ringer.RINGS_FORGOTTEN_MS
        assertTrue(ringer.ring(101))
    }

    @Test
    fun stop_takes_away_a_notification_left_by_a_killed_app() {
        Ringer(device, memory) { now }.stopByPerson()
        assertEquals(1, device.dismissed)
    }

    @Test
    fun stops_by_itself_after_a_minute() {
        ringer.ring(1001)
        val (after, stop) = device.timer!!
        assertEquals(60_000, after)
        stop()
        assertFalse(ringer.ringing.value)
        assertEquals(3, device.level)
    }

    @Test
    fun a_second_call_while_ringing_keeps_the_first_volume() {
        ringer.ring(1001)
        val first = device.timer
        ringer.ring(1002)
        assertTrue(device.timer !== first)
        assertEquals(1, device.announced)
        ringer.stop()
        assertEquals(3, device.level)
    }

    @Test
    fun a_volume_android_would_not_set_back_is_set_back_later() {
        ringer.ring(1001)
        device.refuses = true
        ringer.stop()
        assertEquals(7, device.level)
        device.refuses = false
        ringer.restore()
        assertEquals(3, device.level)
        assertNull(memory.previousVolume)
    }

    @Test
    fun a_volume_left_over_from_a_killed_app_comes_back_unless_changed_since() {
        memory.previousVolume = 2
        device.level = 7
        Ringer(device, memory).restore()
        assertEquals(2, device.level)

        memory.previousVolume = 2
        device.level = 5
        Ringer(device, memory).restore()
        assertEquals(5, device.level)
        assertNull(memory.previousVolume)
    }

    @Test
    fun nothing_is_restored_while_it_rings_and_another_pc_starts_afresh() {
        ringer.ring(1001)
        ringer.restore()
        assertEquals(7, device.level)
        ringer.forget()
        assertFalse(ringer.ringing.value)
        assertEquals(3, device.level)
        assertEquals(0, ringer.seen)
    }

    @Test
    fun the_ring_in_an_answer_is_read() {
        assertEquals(Answer.Ok(null), Answers.ring("""{"ok":{"ring":null}}"""))
        assertEquals(Answer.Ok(1_800_000_000_000L), Answers.ring("""{"ok":{"ring":1800000000000}}"""))
        assertEquals(1_800L, (Answers.state("""{"ok":{"ring":1800}}""") as Answer.Ok).value.ring)
    }
}

private class FakeRingPort : RingPort {
    val answers = LinkedBlockingQueue<Answer<Long?>>()
    val asked = CopyOnWriteArrayList<Long>()
    val opened = CopyOnWriteArrayList<Long>()
    val closed = CopyOnWriteArrayList<Long>()

    override fun open(identity: ByteArray, record: String): Answer<Opened> {
        val handle = opened.size + 1L
        opened.add(handle)
        return Answer.Ok(Opened(handle, record))
    }

    override fun wait(handle: Long, secs: Int, seen: Long): Answer<Long?> {
        assertEquals(120, secs)
        asked.add(seen)
        // Blocks, as the real one does, until the PC has something to say.
        return answers.poll(10, TimeUnit.SECONDS) ?: Answer.Error(LinkCode.Unreachable)
    }

    val watched = CopyOnWriteArrayList<Boolean>()
    val pauseAnswers = LinkedBlockingQueue<Woken>()

    override fun waitWatching(handle: Long, secs: Int, seen: Long, paused: Boolean): Answer<Woken> {
        watched.add(paused)
        return pauseAnswers.poll(10, TimeUnit.SECONDS)?.let { Answer.Ok(it) } ?: Answer.Error(LinkCode.Unreachable)
    }

    override fun close(handle: Long) {
        closed.add(handle)
    }

    /** As the real one: the call that waits on it ends. */
    override fun cut(handle: Long) {
        cut.add(handle)
        answers.add(Answer.Error(LinkCode.Unreachable))
    }
    val cut = CopyOnWriteArrayList<Long>()
}

class RingLoopTest {
    private val port = FakeRingPort()
    private val rung = CopyOnWriteArrayList<Long>()
    @Volatile private var seen = 0L
    @Volatile private var home = true
    @Volatile private var stamp = "first"

    private val loop = RingLoop(
        port,
        target = { if (home) RingTarget(byteArrayOf(1), "record") else null },
        stamp = { stamp },
        seen = { seen },
        ring = {
            rung.add(it)
            seen = it
        },
        pauses = longArrayOf(20, 40, 60_000),
        soonMs = 10,
    )

    @After
    fun stop() {
        loop.stop()
        port.answers.add(Answer.Ok(null))
    }

    private fun until(what: () -> Boolean) {
        val end = System.currentTimeMillis() + 5_000
        while (!what()) {
            check(System.currentTimeMillis() < end) { "not reached" }
            Thread.sleep(5)
        }
    }

    @Test
    fun waits_on_one_connection_and_names_what_it_rang_for() {
        loop.start()
        until { port.asked.size == 1 }
        port.answers.add(Answer.Ok(1001))
        until { port.asked.size == 2 }
        port.answers.add(Answer.Ok(null))
        until { port.asked.size == 3 }
        assertEquals(listOf(1001L), rung.toList())
        assertEquals(listOf(0L, 1001L, 1001L), port.asked.toList())
        assertEquals(1, port.opened.size)
    }

    @Test
    fun a_pause_made_on_the_pc_is_heard_once() {
        val known = java.util.concurrent.atomic.AtomicBoolean(false)
        val changes = java.util.concurrent.atomic.AtomicInteger()
        val watching = RingLoop(
            port,
            target = { RingTarget(byteArrayOf(1), "record") },
            stamp = { "first" },
            seen = { 0 },
            ring = {},
            soonMs = 10,
            pause = { known.get() },
            pauseChanged = { changes.incrementAndGet() },
        )
        watching.start()
        until { port.watched.size == 1 }
        port.pauseAnswers.add(Woken(null, true))
        // Waited against what the PC said, also before the phone has looked for itself.
        until { port.watched.size == 2 }
        known.set(true)
        port.pauseAnswers.add(Woken(null, true))
        until { port.watched.size == 3 }
        assertEquals(listOf(false, true, true), port.watched.toList())
        assertEquals(1, changes.get())
        watching.stop()
        port.pauseAnswers.add(Woken(null, true))
    }

    @Test
    fun a_lost_connection_is_tried_again_after_a_pause() {
        loop.start()
        until { port.asked.size == 1 }
        val failed = System.nanoTime()
        port.answers.add(Answer.Error(LinkCode.Unreachable))
        until { port.asked.size == 2 }
        assertTrue(System.nanoTime() - failed >= 20_000_000)
        assertEquals(listOf(1L), port.closed.toList())
        assertEquals(2, port.opened.size)
    }

    @Test
    fun away_from_home_it_does_nothing_until_something_changes() {
        home = false
        loop.start()
        Thread.sleep(100)
        assertTrue(port.opened.isEmpty())
        home = true
        loop.poke()
        until { port.asked.size == 1 }
    }

    @Test
    fun a_pc_that_cannot_ring_phones_is_left_alone() {
        loop.start()
        until { port.asked.size == 1 }
        port.answers.add(Answer.Error(LinkCode.Unavailable))
        Thread.sleep(300)
        assertEquals(1, port.asked.size)
    }

    @Test
    fun an_answer_that_comes_after_stopping_rings_nothing() {
        loop.start()
        until { port.asked.size == 1 }
        loop.stop()
        port.answers.add(Answer.Ok(1001))
        until { port.closed.size == 1 }
        assertTrue(rung.isEmpty())
    }

    @Test
    fun stopping_hangs_up_and_does_not_wait_for_the_pc() {
        loop.start()
        until { port.asked.size == 1 }
        loop.stop()
        until { port.closed.size == 1 }
        assertEquals(listOf(1L), port.cut)
        assertEquals("no new connection", 1, port.opened.size)
    }

    @Test
    fun another_pairing_gets_another_connection() {
        loop.start()
        until { port.asked.size == 1 }
        loop.pairingChanged()
        Thread.sleep(50)
        assertEquals(1, port.opened.size)
        stamp = "second"
        loop.pairingChanged()
        until { port.opened.size == 2 }
    }
}

/** The real device, on Robolectric's phone. */
@RunWith(RobolectricTestRunner::class)
class RingDeviceTest {
    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private val audio get() = app.getSystemService(AudioManager::class.java)
    private fun volume() = audio.getStreamVolume(AudioManager.STREAM_ALARM)
    private val notifications get() = shadowOf(app.getSystemService(NotificationManager::class.java))

    // Without a test clock the pulsing rings would draw frames for ever.
    @Before
    fun still() {
        Settings.Global.putFloat(app.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 0f)
    }

    @Test
    fun ringing_opens_the_screen_and_offers_stop_and_restores_the_volume() {
        audio.setStreamVolume(AudioManager.STREAM_ALARM, 2, 0)
        assertTrue(app.ringer.ring(1001))
        assertEquals(audio.getStreamMaxVolume(AudioManager.STREAM_ALARM), volume())
        assertEquals(RingActivity::class.java.name, shadowOf(app).nextStartedActivity.component!!.className)
        val notice = notifications.getNotification(AndroidRingDevice.NOTICE_ID)
        assertNotNull(notice.fullScreenIntent)
        assertEquals(listOf("Stop ringing"), notice.actions.map(Notification.Action::title).map { it.toString() })
        // Stop goes through the screen, where Android lets the volume be set.
        assertTrue(shadowOf(notice.actions[0].actionIntent).isActivity)
        app.ringer.stop()
        assertEquals(2, volume())
        assertNull(notifications.getNotification(AndroidRingDevice.NOTICE_ID))
    }

    @Test
    fun it_stops_after_a_minute() {
        audio.setStreamVolume(AudioManager.STREAM_ALARM, 2, 0)
        app.ringer.ring(1001)
        shadowOf(android.os.Looper.getMainLooper()).idleFor(Duration.ofSeconds(59))
        assertTrue(app.ringer.ringing.value)
        shadowOf(android.os.Looper.getMainLooper()).idleFor(Duration.ofSeconds(2))
        assertFalse(app.ringer.ringing.value)
        assertEquals(2, volume())
    }

    @Test
    fun the_notifications_stop_ends_it_and_closes_the_screen() {
        audio.setStreamVolume(AudioManager.STREAM_ALARM, 2, 0)
        app.ringer.ring(1001)
        val activity = Robolectric.buildActivity(RingActivity::class.java, RingActivity.stopIntent(app))
            .setup().get()
        assertFalse(app.ringer.ringing.value)
        assertTrue(activity.isFinishing)
        assertEquals(2, volume())
    }

    @Test
    fun the_screen_closes_at_once_when_nothing_rings() {
        val activity = Robolectric.buildActivity(RingActivity::class.java).setup().get()
        assertTrue(activity.isFinishing)
    }

    @Test
    fun no_other_app_can_make_it_ring_or_stop() {
        val info = app.packageManager.getPackageInfo(
            app.packageName,
            PackageManager.GET_ACTIVITIES or PackageManager.GET_RECEIVERS or PackageManager.GET_SERVICES,
        )
        assertFalse(info.activities!!.single { it.name == RingActivity::class.java.name }.exported)
        val exported = (info.activities.orEmpty().toList() + info.receivers.orEmpty() + info.services.orEmpty())
            .filter { it.exported && it.name.startsWith("app.tether.phone.") }
            .map { it.name.substringAfterLast('.') }
        assertEquals(setOf("MainActivity", "ShareActivity", "SendTileService", "SyncTileService", "AudioTileService", "PickActivity"), exported.toSet())
    }
}
