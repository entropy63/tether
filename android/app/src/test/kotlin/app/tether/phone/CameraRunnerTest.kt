package app.tether.phone

import android.graphics.SurfaceTexture
import android.os.Looper
import android.view.Surface
import app.tether.phone.camera.CameraDesk
import app.tether.phone.camera.CameraMemory
import app.tether.phone.camera.CameraRecord
import app.tether.phone.camera.CameraRunner
import app.tether.phone.camera.CameraState
import app.tether.phone.camera.Heat
import app.tether.phone.camera.Lens
import app.tether.phone.camera.LensKind
import app.tether.phone.camera.Lenses
import app.tether.phone.camera.Notice
import app.tether.phone.camera.Rate
import app.tether.phone.camera.Shot
import app.tether.phone.camera.Video
import app.tether.phone.camera.VideoSize
import app.tether.phone.link.Answer
import app.tether.phone.link.CameraCall
import app.tether.phone.link.CameraNo
import app.tether.phone.link.CameraView
import app.tether.phone.link.LinkCode
import app.tether.phone.link.PhotoAsk
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import java.io.File
import java.time.Duration
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch

/** Everything between the rules and the hardware, with a pretend camera, encoder and PC. */
@RunWith(RobolectricTestRunner::class)
class CameraRunnerTest {
    @get:Rule val folder = TemporaryFolder()
    private val memory = object : CameraMemory {
        override var stopped = 0L
    }
    private var front = Lens("1", true, LensKind.Front, 1f, VideoSize.STEPS, "1", sensor = 270, most = 800, moves = true,
        rates = listOf(Rate(30, 2160), Rate(60, 1080)))
    private val back = Lens("0", false, LensKind.Main, 1f, VideoSize.STEPS, "0", sensor = 90)
    private val port = FakeCameraPort()
    private val eye = FakeEye()
    private val encoder = FakeEncoder(Surface(SurfaceTexture(0)))
    private val body = FakeBody()
    private val states = CopyOnWriteArrayList<CameraState>()
    private val forgotten = CopyOnWriteArrayList<Long>()
    private val slow = CopyOnWriteArrayList<String>()
    private val line = FakeLine()
    private val ears = FakeEars()
    private var mayHear = true
    private val main = shadowOf(Looper.getMainLooper())
    private lateinit var runner: CameraRunner

    @Before
    fun make() {
        port.answers.add(Answer.Ok(line))
        runner = CameraRunner(
            port, CameraDesk({ Lenses(listOf(back, front)) }, { false }, memory),
            CameraRecord(File(folder.root, "record.txt")),
            eye = { _, events -> eye.also { it.events = events } },
            encoder = { _, events -> encoder.also { it.events = events } },
            body = { _, events -> body.also { it.events = events } },
            show = states::add, forget = forgotten::add, cannotHold = slow::add, looper = Looper.getMainLooper(),
            mayHear = { mayHear }, microphone = { ears.listen(it) },
        )
    }

    @After
    fun end() {
        runner.off()
        main.idle()
    }

    /** The pretend clock stands still; the threads of the connection do not. */
    private fun until(what: () -> Boolean) {
        val end = System.currentTimeMillis() + 10_000
        while (true) {
            main.idle()
            if (what()) return
            check(System.currentTimeMillis() < end) { "not reached" }
            Thread.sleep(5)
        }
    }

    private fun live(call: Long = 7) {
        runner.started()
        runner.called(CameraCall(call, "1"))
        until { line.got.isNotEmpty() }
        main.idle()
        encoder.give(key = true)
        until { 2 in line.kinds() }
    }

    private fun letGo() {
        until { !body.awake }
        assertFalse(eye.open)
        assertFalse(encoder.running)
        assertFalse(body.feels)
        until { ears.open == 0 }
    }

    @Test
    fun a_call_ends_in_video() {
        live()
        encoder.give(key = false)
        until { line.kinds().size == 3 }
        assertEquals(listOf(3, 2, 1), line.kinds())
        // Held upright: the front sensor lies three quarters round.
        assertEquals(listOf(3, 1, 0), line.got.first().data.map { it.toInt() })
        assertTrue(body.awake && eye.open && encoder.running)
        assertEquals(1, body.signs)
        assertEquals(Notice.On, states.last().notice)
        assertTrue(encoder.keys > 0)
    }

    @Test
    fun nothing_goes_before_a_picture_that_stands_on_its_own() {
        runner.started()
        runner.called(CameraCall(7))
        until { line.got.isNotEmpty() }
        repeat(3) { encoder.give(key = false) }
        encoder.give(key = true)
        until { line.kinds().size == 2 }
        assertEquals(listOf(3, 2), line.kinds())
    }

    @Test
    fun every_end_lets_go_of_everything() {
        val ends = mapOf<String, () -> Unit>(
            "the PC says stop" to { line.says = "s" },
            "the call is over" to { runner.called(CameraCall(0)) },
            "Stop" to { runner.stopPressed() },
            "another app" to { eye.events.taken() },
            "failed twice" to {
                eye.breaks = IllegalStateException()
                eye.events.failed("x")
            },
            "the encoder failed twice" to {
                repeat(2) { encoder.events.failed("x") }
            },
            "too hot" to { body.events.heat(Heat.Critical) },
            "no service" to { runner.lost() },
        )
        var call = 10L
        for ((name, end) in ends) {
            eye.breaks = null
            body.heat = Heat.Fine
            val next = FakeLine()
            port.answers.add(Answer.Ok(next))
            port.answers.removeAt(0)
            runner.started()
            runner.called(CameraCall(++call, "1"))
            until { next.got.isNotEmpty() }
            assertTrue(name, body.awake)
            if (name == "the PC says stop") next.says = "s" else end()
            until { !body.awake }
            assertFalse(name, eye.open || encoder.running)
            until { next.cuts > 0 || next.closed }
            runner.called(CameraCall(0))
            main.idle()
        }
    }

    @Test
    fun the_switch_goes_off() {
        live()
        runner.off()
        letGo()
        until { line.closed }
        assertEquals(CameraNo.Off.byte, line.got.last().data.single().toInt().toChar())
        runner.called(CameraCall(8))
        main.idle()
        assertFalse(eye.open)
    }

    @Test
    fun stopped_the_pc_hears_why() {
        live()
        runner.stopPressed()
        until { line.closed }
        assertEquals(5, line.got.last().kind)
        assertEquals(0, line.cuts)
        letGo()
    }

    @Test
    fun a_full_window_pauses_the_encoder_and_goes_on_with_a_key_picture() {
        live()
        line.takes = false
        // The first one was taken.
        until { line.says.isEmpty() }
        repeat(12) { encoder.give(key = false) }
        assertFalse(encoder.paused)
        encoder.give(key = false)
        assertTrue(encoder.paused)
        val keys = encoder.keys
        line.says = "aaaaaa"
        until { !encoder.paused }
        assertEquals(keys + 1, encoder.keys)
        val sent = line.kinds().size
        encoder.give(key = false)
        encoder.give(key = true)
        until { line.kinds().size > sent }
        assertEquals(2, line.kinds().last())
    }

    @Test
    fun without_answers_the_line_is_cut_and_made_anew() {
        live()
        line.takes = false
        repeat(14) { encoder.give(key = false) }
        val next = FakeLine()
        port.answers.add(Answer.Ok(next))
        port.answers.removeAt(0)
        until { line.cuts > 0 }
        until { states.last().notice == Notice.Reconnecting }
        assertTrue("the camera stays on", eye.open)
        main.idleFor(Duration.ofMillis(600))
        until { next.got.isNotEmpty() }
        until { states.last().notice == Notice.On }
        assertEquals(3, next.got.first().kind)
    }

    @Test
    fun another_lens_keeps_the_line() {
        live()
        assertEquals(true, runner.front)
        line.wanted = line.info.copy(lens = "0")
        line.says = "u"
        until { eye.opened.size == 2 }
        assertEquals(listOf(front, back), eye.opened.toList())
        encoder.give(key = false)
        encoder.give(key = true)
        until { line.kinds().size == 4 }
        assertEquals(listOf(3, 2, 3, 2), line.kinds())
        assertEquals(listOf(1, 0, 0), line.got.filter { it.kind == 3 }[1].data.map { it.toInt() })
        assertEquals(listOf(7L), port.opened.toList())
        assertEquals("the sign comes once", 1, body.signs)
        assertEquals(false, runner.front)
    }

    @Test
    fun another_rate_reaches_the_camera_and_the_encoder() {
        live()
        line.wanted = line.info.copy(fps = 15, bitrate = 2_400_000)
        line.says = "u"
        until { eye.videos.size == 2 }
        assertEquals(Video(VideoSize(1280, 720), 15, 2_400_000), eye.videos.last())
        assertEquals(eye.videos.toList(), encoder.started.toList())
        assertEquals("over the same line", listOf(7L), port.opened.toList())
    }

    private fun fast() {
        live()
        line.wanted = line.info.copy(fps = 60, bitrate = 6_000_000, steady = true)
        line.says = "u"
        until { eye.videos.last().fps == 60 }
    }

    /** So many [millis] pass, with a picture every [every] of them. */
    private fun give(millis: Int, every: Long) {
        for (n in 0 until millis / every) {
            main.idleFor(Duration.ofMillis(every))
            encoder.give(key = n == 0L)
            // So that none waits for the PC.
            val sent = line.got.count { it.kind in 1..2 }
            if (n % 8 == 7L) until { line.got.count { it.kind in 1..2 } >= sent && !encoder.paused }
        }
        main.idle()
    }

    @Test
    fun sixty_that_come_stay() {
        fast()
        give(6_000, 17)
        assertEquals(60, eye.videos.last().fps)
        assertEquals(emptyList<String>(), slow.toList())
        // It was looked at once: later on a slower camera is not its fault.
        give(6_000, 30)
        assertEquals(2, eye.videos.size)
    }

    @Test
    fun a_moved_picture_says_nothing_of_the_camera() {
        front = front.copy(moves = false, wholes = listOf(VideoSize(1920, 1080) to 60.0))
        fast()
        fun look(view: CameraView) {
            line.wanted = line.info.copy(fps = 60, bitrate = 6_000_000, steady = true, view = view)
            line.says = "u"
            until { eye.looks.lastOrNull() == view }
        }
        give(3_000, 17)
        look(CameraView(300, 500, 0))
        give(8_000, 30)
        assertEquals("cut out by Tether", 2, eye.videos.size)
        look(CameraView(300))
        give(4_500, 30)
        assertEquals("counted from the start again", 2, eye.videos.size)
        give(1_500, 30)
        assertEquals(30, eye.videos.last().fps)
        assertEquals(listOf("1"), slow.toList())
    }

    @Test
    fun too_few_go_to_thirty_over_the_same_line() {
        fast()
        give(4_500, 25)
        assertEquals("not known yet", 2, eye.videos.size)
        give(1_500, 25)
        assertEquals(Video(VideoSize(1280, 720), 30, 4_000_000, steady = true), eye.videos.last())
        assertEquals(3, eye.videos.size)
        assertEquals(eye.videos.toList(), encoder.started.toList())
        assertEquals(listOf("1"), slow.toList())
        assertEquals(listOf(7L), port.opened.toList())
        assertEquals(0, line.cuts)
        // At 30 nothing is counted.
        give(6_000, 50)
        assertEquals(3, eye.videos.size)
    }

    /** Beats and pictures go on, and one answer of the PC has [said]. */
    private fun hear(said: String, view: CameraView) {
        line.wanted = line.wanted.copy(view = view)
        line.says = said
        encoder.give(key = false)
        until { line.says.isEmpty() }
    }

    @Test
    fun another_part_changes_nothing_but_that() {
        live()
        val keys = encoder.keys
        hear("vvv", CameraView(250, -1000, 0))
        until { eye.looks.size == 2 }
        assertEquals(listOf(CameraView(), CameraView(250, -1000, 0)), eye.looks.toList())
        encoder.give(key = false)
        until { line.kinds().size == 4 }
        assertEquals("no new look and no key picture", listOf(3, 2, 1, 1), line.kinds())
        assertEquals(1, eye.opened.size)
        assertEquals(1, encoder.started.size)
        assertEquals(keys, encoder.keys)
        assertEquals("asked once for several", 1, line.asked)
    }

    @Test
    fun while_the_camera_is_busy_only_the_newest_part_waits() {
        live()
        // The thread of the camera stands still: nothing runs on it until `idle`.
        for (zoom in 101..120) {
            line.wanted = line.info.copy(view = CameraView(zoom))
            line.says = "v"
            encoder.give(key = false)
            val end = System.currentTimeMillis() + 5_000
            while (line.asked < zoom - 100) {
                check(System.currentTimeMillis() < end) { "not asked" }
                Thread.sleep(2)
            }
        }
        // The last one is handed over a moment after it was asked for.
        Thread.sleep(50)
        main.idle()
        assertEquals(listOf(CameraView(), CameraView(120)), eye.looks.toList())
    }

    @Test
    fun a_part_in_the_middle_of_another_lens() {
        live()
        line.wanted = line.info.copy(lens = "0")
        line.says = "uv"
        until { eye.opened.size == 2 }
        line.wanted = line.info.copy(view = CameraView(200, 1000, 1000))
        line.says = "uv"
        until { eye.opened.size == 3 }
        // Opened with it, and not told once more.
        assertEquals(listOf(CameraView(), CameraView(), CameraView(200, 1000, 1000)), eye.looks.toList())
        assertEquals(2, line.asked)
    }

    @Test
    fun the_camera_is_lost_while_the_part_changes() {
        live()
        eye.lostAtLook = true
        hear("v", CameraView(300))
        until { eye.opened.size == 2 }
        assertEquals(listOf(CameraView(), CameraView(300), CameraView(300)), eye.looks.toList())
        assertTrue(eye.open)
        assertEquals("the line stays", 1, port.opened.size)
        // And when nothing is open any more, a late one does nothing.
        line.wanted = line.info.copy(view = CameraView(400))
        line.says = "v"
        until { line.asked == 2 }
        runner.stopPressed()
        main.idle()
        letGo()
        assertFalse(eye.open)
    }

    @Test
    fun turned_round_the_pc_hears_it() {
        live()
        body.quarter = 90
        body.events.turned(90)
        until { line.kinds().last() == 3 }
        assertEquals(2, line.got.last { it.kind == 3 }.data[0].toInt())
    }

    @Test
    fun heat_changes_the_size_in_the_same_line() {
        live()
        body.events.heat(Heat.Warm)
        until { encoder.started.size == 2 }
        assertEquals(VideoSize(960, 540), encoder.started.last().size)
        assertEquals(1, port.opened.size)
        until { line.got.any { it.kind == 3 && it.data[2].toInt() == 1 } }
        assertEquals(Heat.Warm, states.last().heat)
    }

    @Test
    fun the_pc_asks_for_a_key_picture() {
        live()
        val keys = encoder.keys
        line.says = "k"
        until { encoder.keys == keys + 1 }
    }

    @Test
    fun another_app_lets_go_again() {
        live()
        eye.events.taken()
        until { states.last().notice == Notice.Busy }
        assertTrue(eye.watching)
        until { line.closed }
        eye.events.free()
        until { eye.open && port.opened.size == 2 }
        assertFalse(eye.watching)
    }

    @Test
    fun heat_is_felt_only_while_it_matters() {
        live()
        body.events.heat(Heat.Critical)
        until { states.last().notice == Notice.Hot }
        assertTrue(body.feels)
        assertFalse(body.awake)
        runner.called(CameraCall(0))
        main.idle()
        assertFalse(body.feels)
    }

    @Test
    fun waiting_does_nothing() {
        runner.started()
        main.idle()
        main.idleFor(Duration.ofHours(1))
        assertTrue("nothing is planned", main.isIdle)
        assertTrue(port.opened.isEmpty() && port.no.isEmpty() && eye.opened.isEmpty() && encoder.started.isEmpty())
        assertFalse(body.awake || body.feels || eye.watching)
    }

    @Test
    fun a_dead_network_does_not_hold_the_camera() {
        live()
        line.stuck = CountDownLatch(1)
        repeat(5) { encoder.give(key = false) }
        Thread.sleep(30)
        runner.stopPressed()
        main.idle()
        assertFalse(eye.open || body.awake)
        line.stuck!!.countDown()
    }

    @Test
    fun a_connection_that_comes_too_late_is_closed() {
        runner.started()
        runner.called(CameraCall(7))
        runner.called(CameraCall(0))
        until { line.cuts == 1 }
        assertTrue(line.got.isEmpty())
        letGo()
    }

    @Test
    fun home_gone_the_call_is_to_be_named_again() {
        live()
        port.answers.add(Answer.Error(LinkCode.Unreachable))
        port.answers.removeAt(0)
        line.broken = true
        until { states.last().notice == Notice.Reconnecting }
        until {
            main.idleFor(Duration.ofMillis(100))
            forgotten.isNotEmpty()
        }
        assertEquals(listOf(7L), forgotten.toList())
        letGo()
    }

    @Test
    fun without_the_right_to_it_the_pc_hears_that_a_tap_is_needed() {
        runner.called(CameraCall(7))
        until { port.no.isNotEmpty() }
        assertEquals(listOf(7L to CameraNo.Touch), port.no.toList())
        assertEquals(Notice.Tap, states.last().notice)
        assertTrue(eye.opened.isEmpty())
    }

    private val jpeg = byteArrayOf(-1, 0xd8.toByte(), -1, 9)

    /** The PC asks for this photo, and the phone has heard of it. */
    private fun press(photo: Long, call: Long = 7) {
        line.photo = PhotoAsk(photo, call)
        line.says = "f"
        until { line.photo == null }
        main.idle()
    }

    @Test
    fun a_photo_goes_its_own_way() {
        live()
        body.quarter = 90
        port.photoWaits = CountDownLatch(1)
        press(3)
        until { eye.photos.isNotEmpty() }
        assertEquals("upright as it is held", listOf(2), eye.photos.toList())
        // A second press, while it is taken and while it is on its way.
        press(4)
        until { line.noPhotos().size == 1 }
        eye.shoot(Shot(jpeg, "beside 4000x3000"))
        press(5)
        until { line.noPhotos().size == 2 }
        assertEquals(listOf(4L to 'b', 5L to 'b'), line.noPhotos())
        // The video goes on meanwhile.
        val sent = line.kinds().size
        encoder.give(key = false)
        until { line.kinds().size > sent }
        port.photoWaits!!.countDown()
        until { port.photos.size == 1 }
        assertEquals(PhotoAsk(3, 7), port.photos.single().first)
        assertSame(jpeg, port.photos.single().second)

        // The next one, which does not get there.
        port.photoWaits = null
        port.photoArrives = false
        until { press(6); eye.photos.size == 2 }
        val before = line.noPhotos().size
        eye.shoot(Shot(jpeg, "alone 4000x3000"))
        until { line.noPhotos().size > before }
        assertEquals(6L to 'l', line.noPhotos().last())
        assertEquals(1, eye.opened.size)
        assertTrue(eye.open && body.awake)
    }

    @Test
    fun a_photo_that_does_not_work_leaves_the_video() {
        live()
        press(3)
        until { eye.photos.size == 1 }
        eye.shoot(Shot(null, "alone SESSION_REFUSED"))
        until { line.noPhotos().isNotEmpty() }
        assertEquals(listOf(3L to 'f'), line.noPhotos())
        encoder.give(key = false)
        main.idleFor(Duration.ofSeconds(10))
        assertEquals(1, eye.opened.size)
        press(4, call = 6)
        until { line.noPhotos().size == 2 }
        assertEquals("of another call", 4L to 'f', line.noPhotos().last())
        assertEquals(1, eye.photos.size)
        // The camera goes off with one that is being taken: all is let go of.
        press(5)
        until { eye.photos.size == 2 }
        runner.stopPressed()
        letGo()
        assertEquals(0, port.photos.size)
    }

    @Test
    fun without_a_picture_after_the_photo_the_same_lens_is_opened_anew() {
        fast()
        encoder.give(key = true)
        press(3)
        until { eye.photos.size == 1 }
        eye.shoot(Shot(jpeg, "alone 4000x3000"))
        until { port.photos.size == 1 }
        val opened = eye.opened.size
        main.idleFor(Duration.ofMillis(2_900))
        assertEquals(opened, eye.opened.size)
        main.idleFor(Duration.ofMillis(200))
        assertEquals(opened + 1, eye.opened.size)
        assertEquals("that says nothing of 60", 60, eye.videos.last().fps)
        assertEquals(emptyList<String>(), slow.toList())
    }

    @Test
    fun a_photo_does_not_count_against_sixty() {
        fast()
        give(3_000, 17)
        press(3)
        until { eye.photos.size == 1 }
        // It stands still, or goes on slowly.
        give(1_500, 100)
        eye.shoot(Shot(jpeg, "beside 4000x3000"))
        give(6_000, 17)
        assertEquals(60, eye.videos.last().fps)
        assertEquals(2, eye.videos.size)
        assertEquals(emptyList<String>(), slow.toList())
    }

    @Test
    fun a_photo_and_another_lens() {
        live()
        // While it is taken: it ends.
        press(3)
        until { eye.photos.size == 1 }
        line.wanted = line.info.copy(lens = "0")
        line.says = "u"
        until { eye.opened.size == 2 }
        until { line.noPhotos().isNotEmpty() }
        assertEquals(listOf(3L to 'f'), line.noPhotos())
        // Before the new one gives a picture: then with that one.
        press(4)
        main.idle()
        assertEquals(1, eye.photos.size)
        encoder.give(key = true)
        until { eye.photos.size == 2 }
        assertEquals("the back one's turn", 1, eye.photos.last())
        eye.shoot(Shot(jpeg, "beside 4000x3000"))
        until { port.photos.size == 1 }
        assertEquals(1, line.noPhotos().size)
    }

    @Test
    fun each_picture_has_its_time_when_the_pc_wants_it() {
        live()
        encoder.give(key = false, time = 5)
        until { line.kinds().size == 3 }
        assertEquals("an older PC", listOf(3, 2, 1), line.kinds())
        line.wanted = line.info.copy(times = true)
        line.says = "v"
        until { line.asked == 1 }
        main.idle()
        encoder.give(key = false, time = 1_000_000)
        until { line.kinds().size == 5 }
        assertEquals(listOf(6, 1), line.kinds().takeLast(2))
        assertEquals(listOf(0, 0, 0, 0, 0, 15, 66, 64), line.got.last { it.kind == 6 }.data.map { it.toInt() })
        assertEquals("nothing else changes", 1, eye.opened.size)
    }

    // Sound.

    private fun say(sound: Boolean) {
        val asked = line.asked
        line.wanted = line.wanted.copy(sound = sound)
        line.says = "v"
        until { line.asked > asked }
        main.idle()
    }

    private fun sounds() = line.got.filter { it.kind == 7 }.map { it.data }
    private fun time(body: ByteArray) = java.nio.ByteBuffer.wrap(body).getLong()
    /** What was last said of it. */
    private fun none() = sounds().lastOrNull()?.size == 8

    @Test
    fun the_microphone_is_on_only_while_the_pc_wants_it() {
        live()
        main.idle()
        assertEquals("nobody asked", 0, ears.mics.size + ears.coders.size)
        say(sound = true)
        until { sounds().size > 5 && states.last().sound }
        assertTrue(sounds().all { it.size == 348 })
        assertEquals("of now", System.nanoTime() / 1_000.0, time(sounds().last()).toDouble(), 2_000_000.0)
        assertTrue(sounds().zipWithNext().all { (a, b) -> time(b) > time(a) })
        encoder.give(key = false)
        until { line.kinds().count { it == 1 } == 1 }
        say(sound = true)
        assertEquals("said twice, and still the same one", 1, ears.mics.size)
        say(sound = false)
        until { ears.open == 0 }
        assertFalse(states.last().sound)
        assertEquals("the video has not noticed", 1, eye.opened.size)
        val had = sounds().size
        runner.soundChanged()
        main.idle()
        assertEquals(had, sounds().size)
        assertEquals(1, ears.mics.size)
    }

    @Test
    fun not_allowed_the_pc_is_told_and_gets_the_video() {
        mayHear = false
        live()
        say(sound = true)
        until { none() }
        assertEquals(0, ears.mics.size)
        assertFalse(states.any { it.sound })
        encoder.give(key = false)
        until { 1 in line.kinds() }
        // Allowed while it goes on, and taken back.
        mayHear = true
        runner.soundChanged()
        until { sounds().last().size > 8 && states.last().sound }
        mayHear = false
        runner.soundChanged()
        until { ears.open == 0 && none() }
        until { !states.last().sound }
        assertTrue(eye.open && encoder.running)
    }

    @Test
    fun whatever_becomes_of_the_microphone_the_video_goes_on() {
        live()
        say(sound = true)
        for (fault in listOf<() -> Unit>(
            { ears.mics.last().dead = true },
            { ears.coders.last().dead = true },
            { ears.mics.last().run { muted = true } },
        )) {
            until { sounds().isNotEmpty() && !none() && states.last().sound }
            val before = sounds().size
            fault()
            until { sounds().drop(before).any { it.size == 8 } }
            until { !states.last().sound || sounds().last().size > 8 }
            val pictures = line.kinds().count { it == 1 }
            encoder.give(key = false)
            until { line.kinds().count { it == 1 } > pictures }
            ears.mics.last().muted = false
        }
        assertEquals(Notice.On, states.last().notice)
        assertEquals(1, eye.opened.size)
        runner.stopPressed()
        letGo()
    }

    @Test
    fun every_end_lets_go_of_the_microphone() {
        for (end in listOf<() -> Unit>({ line.says = "s" }, { runner.called(CameraCall(0)) }, { runner.stopPressed() })) {
            line.wanted = line.info
            live(call = 7L + ears.mics.size)
            say(sound = true)
            until { ears.open == 2 }
            end()
            letGo()
            line.cutsForgotten()
        }
    }

    @Test
    fun a_connection_that_comes_back_has_sound_at_once() {
        val second = FakeLine(line.info.copy(sound = true))
        port.answers.clear()
        port.answers.addAll(listOf(Answer.Ok(line), Answer.Ok(second)))
        live()
        say(sound = true)
        until { ears.mics.size == 1 }
        line.broken = true
        until {
            main.idleFor(Duration.ofMillis(100))
            second.got.any { it.kind == 7 && it.data.size > 8 }
        }
        until { ears.open == 2 }
        assertEquals(2, ears.mics.size)
    }
}
