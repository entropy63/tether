package app.tether.phone

import android.content.Intent
import android.media.AudioManager
import app.tether.phone.data.Settings
import app.tether.phone.link.Answers
import app.tether.phone.find.RingTarget
import app.tether.phone.link.Answer
import app.tether.phone.link.LinkCode
import app.tether.phone.link.Opened
import app.tether.phone.sound.AndroidSoundDevice
import app.tether.phone.sound.MediaAction
import app.tether.phone.sound.PhoneMedia
import app.tether.phone.sound.SoundDevice
import app.tether.phone.sound.SoundLoop
import app.tether.phone.sound.SoundPort
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import android.os.Looper
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

internal class FakeSound : SoundDevice {
    @Volatile var now = PhoneMedia(40, muted = false, playing = true)
    val applied = CopyOnWriteArrayList<MediaAction>()
    @Volatile var changed: (() -> Unit)? = null

    override fun read() = now
    override fun apply(action: MediaAction) {
        applied += action
        if (action is MediaAction.SetVolume) now = now.copy(volume = action.percent)
    }
    override fun watch(changed: () -> Unit) {
        this.changed = changed
    }
    override fun stopWatching() {
        changed = null
    }
}

private class FakePc : SoundPort {
    @Volatile var takesSound = true
    val opened = CopyOnWriteArrayList<Long>()
    val closed = CopyOnWriteArrayList<Long>()
    val cut = CopyOnWriteArrayList<Long>()
    val reports = CopyOnWriteArrayList<Pair<Long, PhoneMedia>>()
    val answers = LinkedBlockingQueue<Answer<List<MediaAction>>>()
    @Volatile var waits = 0

    override fun open(identity: ByteArray, record: String): Answer<Opened> {
        val handle = opened.size + 1L
        opened += handle
        return Answer.Ok(Opened(handle, "pc"))
    }
    override fun supported(handle: Long): Answer<Boolean> = Answer.Ok(takesSound)
    override fun report(handle: Long, media: PhoneMedia): Answer<Unit> {
        reports += handle to media
        return Answer.Ok(Unit)
    }
    override fun wait(handle: Long, secs: Int): Answer<List<MediaAction>> {
        waits++
        return answers.poll(20, TimeUnit.SECONDS) ?: Answer.Error(LinkCode.Unreachable)
    }
    override fun close(handle: Long) {
        closed += handle
    }
    override fun cut(handle: Long) {
        cut += handle
        // As the real one: the wait on it ends.
        answers += Answer.Error(LinkCode.Unreachable)
    }
}

@RunWith(RobolectricTestRunner::class)
class SoundTest {
    private val pc = FakePc()
    private val sound = FakeSound()
    @Volatile private var allowed = true
    @Volatile private var paired = true
    @Volatile private var pairing = "first"

    private val loop = SoundLoop(
        pc, sound,
        target = { if (paired) RingTarget(ByteArray(1), "pc") else null },
        stamp = { pairing },
        allowed = { allowed },
        pauses = longArrayOf(20, 60_000),
        soonMs = 5,
        joinMs = 10,
        settleMs = 30,
    )

    @After
    fun stop() = loop.stop()

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 10_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what" }
            Thread.sleep(5)
        }
    }

    @Test
    fun it_tells_the_pc_first_then_does_what_it_asks() {
        loop.start()
        until("waiting") { pc.waits == 1 }
        assertEquals(listOf(1L to sound.now), pc.reports.toList())
        pc.answers += Answer.Ok(listOf(MediaAction.PlayPause, MediaAction.SetVolume(35)))
        until("done and asked again") { pc.waits == 2 }
        assertEquals(listOf(MediaAction.PlayPause, MediaAction.SetVolume(35)), sound.applied.toList())
        // What that changed goes back, on a connection of its own.
        until("told") { pc.reports.size == 2 }
        assertEquals(2L to PhoneMedia(35, muted = false, playing = true), pc.reports[1])
    }

    @Test
    fun only_changes_are_told_and_quick_ones_go_as_one() {
        loop.start()
        until("waiting") { pc.waits == 1 }
        sound.changed!!()
        Thread.sleep(150)
        assertEquals("nothing is different", 1, pc.reports.size)
        for (volume in 41..60) {
            sound.now = sound.now.copy(volume = volume)
            sound.changed!!()
        }
        until("told") { pc.reports.size >= 2 }
        Thread.sleep(150)
        assertEquals(2, pc.reports.size)
        assertEquals(60, pc.reports.last().second.volume)
    }

    @Test
    fun the_battery_goes_with_the_sound_and_only_when_it_changes() {
        sound.now = sound.now.copy(battery = 80)
        loop.start()
        until("waiting") { pc.waits == 1 }
        assertEquals(80, pc.reports.single().second.battery)
        sound.changed!!()
        Thread.sleep(150)
        assertEquals("the same battery is no news", 1, pc.reports.size)
        sound.now = sound.now.copy(charging = true)
        sound.changed!!()
        until("told") { pc.reports.size == 2 }
        assertTrue(pc.reports[1].second.charging)
    }

    @Test
    fun a_late_change_of_playing_is_caught_by_one_more_look() {
        loop.start()
        until("waiting") { pc.waits == 1 }
        sound.changed!!()
        Thread.sleep(20)
        sound.now = sound.now.copy(playing = false)
        until("told") { pc.reports.size == 2 }
        assertEquals(false, pc.reports[1].second.playing)
    }

    @Test
    fun an_older_pc_is_sent_nothing_new() {
        pc.takesSound = false
        loop.start()
        until("given up for now") { pc.closed.size == 1 }
        sound.now = sound.now.copy(volume = 90)
        sound.changed!!()
        Thread.sleep(150)
        assertTrue(pc.reports.isEmpty())
        assertEquals(0, pc.waits)
        assertEquals(1, pc.opened.size)
    }

    @Test
    fun switched_off_it_does_nothing_even_with_an_answer_under_way() {
        loop.start()
        until("waiting") { pc.waits == 1 }
        allowed = false
        pc.answers += Answer.Ok(listOf(MediaAction.Next))
        until("closed") { 1L in pc.closed }
        assertTrue(sound.applied.isEmpty())
        loop.stop()
        loop.start()
        assertEquals("not started while off", null, sound.changed)
        assertEquals(1, pc.opened.size)
    }

    @Test
    fun stopping_hangs_up_the_wait_at_once() {
        loop.start()
        until("waiting") { pc.waits == 1 }
        loop.stop()
        assertEquals(listOf(1L), pc.cut.toList())
        until("closed") { 1L in pc.closed }
        Thread.sleep(100)
        assertEquals("nothing opened after", 1, pc.opened.size)
    }

    @Test
    fun unpaired_it_opens_nothing_until_poked() {
        paired = false
        loop.start()
        Thread.sleep(100)
        assertTrue(pc.opened.isEmpty())
        paired = true
        loop.poke()
        until("waiting") { pc.waits == 1 }
    }

    @Test
    fun nothing_from_a_pc_it_is_no_longer_paired_with_is_done() {
        loop.start()
        until("waiting") { pc.waits == 1 }
        pairing = "second"
        pc.answers += Answer.Ok(listOf(MediaAction.Next))
        until("the new pairing") { pc.waits == 2 }
        assertTrue(sound.applied.isEmpty())
        assertTrue(1L in pc.closed)
    }

    @Test
    fun a_new_pairing_starts_over_and_nothing_starts_by_it() {
        loop.pairingChanged()
        loop.restart()
        assertEquals("not running", null, sound.changed)
        loop.start()
        until("waiting") { pc.waits == 1 }
        loop.pairingChanged()
        Thread.sleep(100)
        assertEquals("the same pairing", 1, pc.opened.size)
        pairing = "second"
        loop.pairingChanged()
        until("a new connection") { pc.opened.size == 2 }
    }

    @Test
    fun the_cores_answers_are_read_and_only_listed_actions_come_through() {
        assertEquals(Answer.Ok(true), Answers.phoneSound("""{"ok":{"phone_sound":true}}"""))
        assertEquals(Answer.Ok(false), Answers.phoneSound("""{"ok":{"volume":3}}"""))
        assertEquals(
            Answer.Ok(listOf(MediaAction.PlayPause, MediaAction.Previous, MediaAction.SetMuted(false))),
            Answers.media(
                """{"ok":[{"do":"play_pause"},{"do":"unknown"},{"do":"previous"},{"do":"set_volume","percent":101},
                   {"do":"set_volume"},{"do":"shell","run":"x"},{"do":"set_muted","muted":false}]}""",
            ),
        )
        assertEquals(Answer.Error(LinkCode.Unreachable), Answers.media("""{"error":"unreachable"}"""))
        assertEquals(Answer.Error(LinkCode.Protocol), Answers.media("""{"ok":7}"""))
    }

    @Test
    fun the_switch_is_on_by_default_and_remembered() {
        val app = RuntimeEnvironment.getApplication()
        assertTrue(Settings(app).prefs.value.pcSound)
        Settings(app).setPcSound(false)
        assertEquals(false, Settings(app).prefs.value.pcSound)
    }

    @Test
    fun a_lost_link_is_opened_again_and_told_again() {
        loop.start()
        until("waiting") { pc.waits == 1 }
        pc.answers += Answer.Error(LinkCode.Unreachable)
        until("back") { pc.waits == 2 }
        assertEquals(2, pc.reports.size)
        assertEquals(listOf(1L, 2L), pc.reports.map { it.first })
    }

    @Test
    fun the_phone_volume_goes_both_ways_in_percent() {
        val app = RuntimeEnvironment.getApplication()
        val audio = app.getSystemService(AudioManager::class.java)
        val device = AndroidSoundDevice(app)
        val max = audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC)
        device.apply(MediaAction.SetVolume(100))
        assertEquals(max, audio.getStreamVolume(AudioManager.STREAM_MUSIC))
        assertEquals(100, device.read().volume)
        device.apply(MediaAction.SetVolume(0))
        assertEquals(0, device.read().volume)
        // Out of range is held to the range.
        device.apply(MediaAction.SetVolume(400))
        assertEquals(100, device.read().volume)

        var heard = 0
        device.watch { heard++ }
        app.sendBroadcast(Intent("android.media.VOLUME_CHANGED_ACTION"))
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals(1, heard)
        device.stopWatching()
        app.sendBroadcast(Intent("android.media.VOLUME_CHANGED_ACTION"))
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals(1, heard)
    }
}
