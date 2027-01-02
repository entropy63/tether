package app.tether.phone

import app.tether.phone.camera.CameraDesk
import app.tether.phone.camera.CameraMemory
import app.tether.phone.camera.Do
import app.tether.phone.camera.Heat
import app.tether.phone.camera.Lens
import app.tether.phone.camera.LensKind
import app.tether.phone.camera.Lenses
import app.tether.phone.camera.Notice
import app.tether.phone.camera.Rate
import app.tether.phone.camera.Video
import app.tether.phone.camera.VideoSize
import app.tether.phone.link.CameraCall
import app.tether.phone.link.CameraInfo
import app.tether.phone.link.CameraNo
import app.tether.phone.link.CameraView
import app.tether.phone.link.LinkCode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The phone's rules, with a pretend clock and nothing else. */
class CameraDeskTest {
    private class Memory : CameraMemory {
        override var stopped = 0L
    }

    private val front = Lens("1", true, LensKind.Front, 1f, VideoSize.STEPS, "1", most = 800, moves = true)
    private val back = Lens("0", false, LensKind.Main, 1f, VideoSize.STEPS, "0")
    private val tele = Lens("5", false, LensKind.Tele, 3f, VideoSize.STEPS, "5")
    private var lenses = Lenses(listOf(back, tele, front))
    private val memory = Memory()
    private var askFirst = false
    /** What the person has chosen on the PC. */
    private var wanted = "1"
    private var now = 1_000_000L
    private val desk = CameraDesk({ lenses }, { askFirst }, memory)

    private val small = Video(VideoSize(1280, 720), 30, 4_000_000)
    private val info = CameraInfo("1", 1280, 720, 30, 4_000_000)
    private val off = listOf(Do.CloseCamera, Do.Disconnect(null))

    /** Notes are for the record only. */
    private fun List<Do>.orders() = filter { it !is Do.Note }
    private fun call(number: Long, locked: Boolean = false, heat: Heat = Heat.Fine) =
        desk.called(CameraCall(number, wanted), locked, heat, now).orders()

    private fun ready() = desk.started(now)
    private fun live(number: Long = 7) {
        ready()
        call(number)
        desk.cameraOpened(now)
        desk.connected(info.copy(lens = wanted), now)
        desk.firstPicture(now)
    }

    // Waiting.

    @Test
    fun switched_on_it_is_ready_and_costs_nothing() {
        assertEquals(listOf(Do.Show(Notice.Ready)), ready())
        assertEquals(emptyList<Do>(), desk.tick(now + 3_600_000))
        // Android starts the service again: nothing new.
        assertEquals(emptyList<Do>(), ready())
    }

    @Test
    fun a_call_opens_the_camera_and_the_connection_at_once() {
        ready()
        assertEquals(
            listOf(
                Do.OpenCamera(front, small), Do.Connect(7), Do.Show(Notice.On), Do.Wake(5_000),
            ),
            call(7),
        )
        now += 150
        assertEquals(listOf(Do.Sign, Do.Wake(3_000)), desk.cameraOpened(now).orders())
        now += 100
        // The size is the one it was opened with: it is not opened again.
        assertEquals(listOf(Do.Wake(2_900)), desk.connected(info, now).orders())
        now += 300
        assertEquals(listOf(Do.Wake(null)), desk.firstPicture(now).orders())
    }

    @Test
    fun the_same_call_twice_is_one() {
        live()
        assertEquals(emptyList<Do>(), call(7))
    }

    @Test
    fun another_call_in_its_place_begins_anew() {
        live()
        val orders = call(8)
        assertEquals(off, orders.take(2))
        assertTrue(Do.Connect(8) in orders)
    }

    @Test
    fun locked_and_ask_first_waits_for_a_tap() {
        askFirst = true
        ready()
        assertEquals(
            listOf(Do.SayNo(7, CameraNo.Touch), Do.Show(Notice.Tap), Do.Wake(null)), call(7, locked = true),
        )
        // The tap starts the service once more. No sign: the person is there.
        assertEquals(
            listOf(Do.OpenCamera(front, small), Do.Connect(7), Do.Show(Notice.On), Do.Wake(5_000)),
            desk.started(now).orders(),
        )
        assertFalse(Do.Sign in desk.cameraOpened(now))
    }

    @Test
    fun every_call_asks_anew() {
        ready()
        desk.lost()
        call(7)
        assertTrue(Do.Show(Notice.Tap) in call(8))
    }

    @Test
    fun ask_first_does_not_ask_while_the_phone_is_unlocked_nor_turn_on_when_it_may() {
        askFirst = true
        ready()
        assertTrue(Do.OpenCamera(front, small) in call(7))
        desk.over()
        askFirst = false
        assertTrue(Do.OpenCamera(front, small) in call(8, locked = true))
        assertTrue(Do.Sign in desk.cameraOpened(now))
    }

    @Test
    fun without_the_right_it_asks_for_a_tap() {
        assertEquals(
            listOf(Do.SayNo(7, CameraNo.Touch), Do.Show(Notice.Tap), Do.Wake(null)), call(7),
        )
        assertEquals(listOf(Do.Show(Notice.Again), Do.Wake(null)), call(0))
        assertEquals(listOf(Do.Show(Notice.Ready)), ready())
    }

    @Test
    fun refused_by_android_it_asks_for_a_tap_before_anyone_calls() {
        assertEquals(listOf(Do.Show(Notice.Again)), desk.lost())
    }

    @Test
    fun the_service_ends_in_the_middle() {
        live()
        assertEquals(
            listOf(Do.CloseCamera, Do.Disconnect(CameraNo.Touch), Do.Show(Notice.Tap), Do.Wake(null)),
            desk.lost().orders(),
        )
    }

    @Test
    fun a_device_without_any_camera_says_so() {
        lenses = Lenses(emptyList())
        ready()
        assertTrue(Do.SayNo(7, CameraNo.Failed) in call(7))
    }

    // Opening.

    @Test
    fun no_answer_from_the_camera_is_tried_once_more_without_dialling_twice() {
        ready()
        call(7)
        assertEquals(listOf(Do.Wake(1)), desk.tick(now + 4_999).orders())
        now += 5_000
        val again = desk.tick(now)
        assertEquals(Do.Note("failed", "no answer"), again.first())
        assertEquals(listOf(Do.CloseCamera, Do.OpenCamera(front, small), Do.Wake(5_000)), again.orders())
    }

    @Test
    fun failed_twice_needs_a_tap_and_says_why() {
        ready()
        call(7)
        desk.failed("CAMERA_DISABLED", now)
        val end = desk.failed("CAMERA_DISABLED", now)
        // The connection is still being made, so the reason goes another way.
        assertEquals(off + Do.SayNo(7, CameraNo.Failed) + Do.Show(Notice.Tap) + Do.Wake(null), end.orders())
        assertTrue(Do.Note("gave up", "CAMERA_DISABLED") in end)
        assertTrue(Do.OpenCamera(front, small) in desk.started(now))
    }

    @Test
    fun no_picture_in_time_is_a_failure() {
        ready()
        call(7)
        desk.connected(info, now)
        desk.cameraOpened(now)
        now += 3_000
        assertEquals(Do.Note("failed", "no picture"), desk.tick(now).first())
        desk.cameraOpened(now)
        now += 3_000
        assertEquals(Do.Disconnect(CameraNo.Failed), desk.tick(now).orders()[1])
    }

    @Test
    fun a_lens_that_does_not_open_gives_way_to_the_main_one() {
        wanted = "5"
        ready()
        assertTrue(Do.OpenCamera(tele, small) in call(7))
        assertTrue(Do.OpenCamera(back, small) in desk.failed("ERROR_CAMERA_DEVICE", now))
        // The PC still names the one that does not open: that is no reason to try it again at once.
        assertFalse(desk.connected(info.copy(lens = "5"), now).any { it is Do.OpenCamera })
    }

    @Test
    fun failing_right_after_each_picture_is_not_tried_for_ever() {
        live()
        desk.failed("x", now)
        desk.cameraOpened(now)
        desk.firstPicture(now)
        assertTrue(Do.Show(Notice.Tap) in desk.failed("x", now))
    }

    @Test
    fun a_failure_after_a_good_while_is_a_new_one() {
        live()
        desk.failed("x", now)
        desk.cameraOpened(now)
        desk.firstPicture(now)
        now += 60_000
        assertTrue(Do.OpenCamera(front, small) in desk.failed("x", now))
    }

    // The PC takes another size than it asked for.
    @Test
    fun what_the_pc_takes_is_what_counts() {
        ready()
        desk.called(CameraCall(7, "1", 1920, 1080, 30), false, Heat.Fine, now)
        assertTrue(Do.OpenCamera(front, small) in desk.connected(info, now))
        assertTrue(Do.OpenCamera(back, small) in desk.connected(info.copy(lens = "0"), now))
    }

    @Test
    fun a_lens_that_this_device_has_not_named_is_never_opened() {
        wanted = "9"
        ready()
        assertTrue(Do.OpenCamera(front, small) in call(7))
    }

    // The connection.

    @Test
    fun redials_get_slower_and_stop() {
        live()
        val start = now
        assertEquals(listOf(Do.Show(Notice.Reconnecting), Do.Wake(500)), desk.cut(null, now).orders())
        val dialled = mutableListOf<Long>()
        while (true) {
            now += 100
            val orders = desk.tick(now)
            if (orders.any { it is Do.Connect }) {
                dialled += now - start
                desk.cut(LinkCode.Unreachable, now)
            }
            if (Do.CloseCamera in orders) {
                assertTrue(Do.Show(Notice.Ready) in orders)
                assertTrue(Do.Forget(7) in orders)
                break
            }
        }
        assertEquals(listOf(500L, 1_500L, 3_500L, 7_500L), dialled)
        assertEquals(10_000, now - start)
        // The PC offers it again when home is back; the camera comes back without another sign.
        val again = call(7)
        assertTrue(Do.Connect(7) in again)
        assertFalse(Do.Sign in desk.cameraOpened(now))
    }

    @Test
    fun a_connection_that_comes_back_goes_on_with_the_same_camera() {
        live()
        desk.cut(null, now)
        now += 500
        assertEquals(listOf(Do.Connect(7), Do.Wake(9_500)), desk.tick(now).orders())
        assertEquals(listOf(Do.Show(Notice.On), Do.Wake(null)), desk.connected(info, now).orders())
    }

    @Test
    fun a_pc_that_does_not_want_it_any_more_is_not_dialled_again() {
        for (code in listOf(
            LinkCode.CameraGone, LinkCode.CameraOff, LinkCode.CameraTaken, LinkCode.CameraHome, LinkCode.NotPaired,
        )) {
            ready()
            call(memory.stopped + 10 + code.ordinal)
            assertEquals(code.wire, off + Do.Show(Notice.Ready) + Do.Wake(null), desk.cut(code, now).orders())
        }
    }

    @Test
    fun a_late_connection_is_closed() {
        ready()
        call(7)
        assertEquals(off + Do.Show(Notice.Ready) + Do.Wake(null), call(0))
        assertEquals(listOf(Do.Disconnect(null)), desk.connected(info, now))
    }

    @Test
    fun late_news_of_a_closed_camera_is_nothing() {
        live()
        desk.over()
        assertEquals(
            emptyList<Do>(),
            desk.firstPicture(now) + desk.cameraOpened(now) + desk.failed("x", now) + desk.taken() + desk.free(now) +
                desk.cut(null, now) + desk.use(info, now) + desk.stopPressed() + desk.tick(now),
        )
    }

    // The person.

    @Test
    fun stop_holds_until_the_app_lets_go_and_leaves_the_notice() {
        live()
        assertEquals(
            listOf(Do.CloseCamera, Do.Disconnect(CameraNo.Stopped), Do.Show(Notice.Stopped), Do.Wake(null)),
            desk.stopPressed().orders(),
        )
        assertEquals(emptyList<Do>(), call(7) + desk.stopPressed())
        assertEquals(listOf(Do.Show(Notice.Ready), Do.Wake(null)), call(0))
        assertTrue(Do.OpenCamera(front, small) in call(8))
    }

    @Test
    fun stop_also_holds_when_the_app_was_started_again_in_between() {
        memory.stopped = 7
        ready()
        assertEquals(
            listOf(Do.SayNo(7, CameraNo.Stopped), Do.Show(Notice.Stopped), Do.Wake(null)), call(7),
        )
    }

    @Test
    fun the_switch_goes_off() {
        live()
        assertEquals(
            listOf(Do.CloseCamera, Do.Disconnect(CameraNo.Off), Do.Show(Notice.None), Do.Wake(null)),
            desk.switchedOff().orders(),
        )
    }

    @Test
    fun another_lens_over_the_same_connection_waits_for_its_picture() {
        live()
        val changed = desk.use(info.copy(lens = "5"), now).orders()
        assertEquals(listOf(Do.OpenCamera(tele, small), Do.Wake(5_000)), changed)
        assertFalse(Do.Sign in desk.cameraOpened(now))
        desk.firstPicture(now)
        // What is sent already needs nothing.
        assertEquals(emptyList<Do>(), desk.use(info.copy(lens = "5"), now))
    }

    @Test
    fun another_size_of_the_same_lens() {
        live()
        val large = CameraInfo("1", 3840, 2160, 30, 28_000_000)
        assertTrue(Do.OpenCamera(front, Video(VideoSize(3840, 2160), 30, 28_000_000)) in desk.use(large, now))
        // Warm: one size down from what is wanted now.
        assertTrue(Do.OpenCamera(front, Video(VideoSize(2560, 1440), 30, 14_000_000)) in desk.heat(Heat.Warm, now))
    }

    @Test
    fun another_rate_opens_the_camera_anew() {
        lenses = Lenses(listOf(back, front.copy(rates = listOf(Rate(15, 2160), Rate(30, 2160)))))
        ready()
        // Opened early at the rate of the call: the PC then says the same, and nothing is opened twice.
        val first = desk.called(CameraCall(7, "1", 1280, 720, 15, steady = true), false, Heat.Fine, now)
        val slow = Video(VideoSize(1280, 720), 15, 2_400_000, steady = true)
        assertTrue(Do.OpenCamera(lenses.all[1], slow) in first)
        val held = info.copy(fps = 15, bitrate = 2_400_000, steady = true)
        assertFalse(desk.connected(held, now).any { it is Do.OpenCamera })
        assertTrue(Do.OpenCamera(lenses.all[1], small.copy(steady = true)) in desk.use(info.copy(steady = true), now))
        // "Auto" is another thing than 30.
        assertTrue(Do.OpenCamera(lenses.all[1], small) in desk.use(info, now))
        assertEquals(emptyList<Do>(), desk.use(info, now))
    }

    private val quick = front.copy(rates = listOf(Rate(15, 2160), Rate(30, 2160), Rate(60, 1080)))
    private val sixty = info.copy(fps = 60, bitrate = 6_000_000, steady = true)
    private val fast = Video(VideoSize(1280, 720), 60, 6_000_000, steady = true)
    private val held = small.copy(steady = true)

    private fun liveAtSixty(heat: Heat = Heat.Fine) {
        lenses = Lenses(listOf(back, quick))
        ready()
        call(7, heat = heat)
        desk.cameraOpened(now)
        assertTrue(desk.connected(sixty, now).any { it is Do.OpenCamera && it.video.fps == 60 })
        desk.cameraOpened(now)
        desk.firstPicture(now)
    }

    @Test
    fun too_slow_for_sixty() {
        liveAtSixty()
        assertEquals(
            listOf(Do.OpenCamera(quick, held), Do.CannotHold("1"), Do.Wake(5_000)), desk.tooSlow(now).orders(),
        )
        desk.cameraOpened(now)
        desk.firstPicture(now)
        // The PC says 60 until it has heard of it, and then 30: both are what is made.
        assertEquals(emptyList<Do>(), desk.use(sixty.copy(view = CameraView()), now))
        assertEquals(emptyList<Do>(), desk.use(info.copy(steady = true), now))
        assertEquals("at 30 there is nothing to learn", emptyList<Do>(), desk.tooSlow(now))
        // It counts for this call; for later ones the lens does not tell 60 any more.
        desk.over()
        assertTrue(Do.OpenCamera(quick, fast) in desk.called(CameraCall(8, "1", 1280, 720, 60, steady = true), false, Heat.Fine, now))
    }

    @Test
    fun a_hot_phone_learns_nothing_but_goes_slower() {
        liveAtSixty(Heat.Warm)
        val orders = desk.tooSlow(now).orders()
        assertEquals(Do.OpenCamera(quick, Video(VideoSize(960, 540), 30, 2_000_000, steady = true)), orders.first())
        assertFalse(orders.any { it is Do.CannotHold })
    }

    @Test
    fun a_session_that_android_refuses_at_sixty() {
        lenses = Lenses(listOf(back, quick))
        ready()
        desk.called(CameraCall(7, "1", 1280, 720, 60, steady = true), false, Heat.Fine, now)
        desk.cameraOpened(now)
        val orders = desk.failed("SESSION_REFUSED", now).orders()
        assertEquals(listOf(Do.OpenCamera(quick, held), Do.CannotHold("1")), orders.take(2))
        // That was no try: the next one is the first, and only the one after it gives up.
        desk.cameraOpened(now)
        assertTrue(Do.OpenCamera(quick, held) in desk.failed("SESSION_REFUSED", now))
        desk.cameraOpened(now)
        assertTrue(Do.Show(Notice.Tap) in desk.failed("SESSION_REFUSED", now))
    }

    @Test
    fun another_fault_at_sixty_teaches_nothing() {
        lenses = Lenses(listOf(back, quick))
        ready()
        desk.called(CameraCall(7, "1", 1280, 720, 60, steady = true), false, Heat.Fine, now)
        desk.cameraOpened(now)
        val orders = desk.failed("no picture", now).orders()
        assertEquals(Do.OpenCamera(quick, held), orders.first())
        assertFalse(orders.any { it is Do.CannotHold })
    }

    @Test
    fun another_part_is_all_that_changes() {
        live()
        val part = CameraView(250, -1000, 0)
        assertEquals(listOf<Do>(Do.Look(part)), desk.use(info.copy(view = part), now))
        assertEquals(emptyList<Do>(), desk.use(info.copy(view = part), now))
        // The other lens can neither zoom nor move.
        assertTrue(Do.OpenCamera(tele, small) in desk.use(info.copy(lens = "5", view = part), now))
        assertEquals(emptyList<Do>(), desk.use(info.copy(lens = "5"), now))
    }

    @Test
    fun a_part_is_kept_through_everything_but_the_end_of_the_call() {
        ready()
        call(7)
        val part = CameraView(250, 10, 20)
        // The camera was opened early, before the PC had said which part.
        assertTrue(Do.Look(part) in desk.connected(info.copy(view = part), now))
        desk.cameraOpened(now)
        desk.firstPicture(now)
        assertTrue(Do.OpenCamera(front, Video(VideoSize(960, 540), 30, 2_000_000), part) in desk.heat(Heat.Warm, now))
        desk.heat(Heat.Fine, now)
        desk.cut(null, now)
        now += 500
        desk.tick(now)
        assertFalse(desk.connected(info.copy(view = part), now).any { it is Do.Look || it is Do.OpenCamera })
        assertTrue(Do.OpenCamera(front, small, part) in desk.failed("CAMERA_DISCONNECTED", now))
        desk.over()
        assertTrue(Do.OpenCamera(front, small) in call(8))
    }

    @Test
    fun a_part_while_another_lens_is_still_opening() {
        live()
        desk.use(info.copy(lens = "0"), now)
        desk.use(info, now)
        val part = CameraView(300)
        assertEquals("not opened once more", listOf<Do>(Do.Look(part)), desk.use(info.copy(view = part), now))
    }

    @Test
    fun the_connection_lost_the_lens_stays() {
        live()
        desk.use(info.copy(lens = "0"), now)
        desk.cut(null, now)
        now += 500
        assertEquals(listOf(Do.Connect(7), Do.Wake(4_500)), desk.tick(now).orders())
        assertFalse(desk.connected(info.copy(lens = "0"), now).any { it is Do.OpenCamera })
    }

    // Other apps, and heat.

    @Test
    fun another_app_takes_it_and_gives_it_back() {
        live()
        assertEquals(
            listOf(Do.CloseCamera, Do.Disconnect(CameraNo.InUse), Do.Show(Notice.Busy), Do.Wake(null)),
            desk.taken().orders(),
        )
        assertEquals(
            listOf(Do.OpenCamera(front, small), Do.Connect(7), Do.Show(Notice.On), Do.Wake(5_000)),
            desk.free(now).orders(),
        )
    }

    @Test
    fun warm_is_smaller_and_hot_is_slower() {
        live()
        val smaller = Video(VideoSize(960, 540), 30, 2_000_000)
        assertEquals(
            listOf(
                Do.OpenCamera(front, smaller), Do.Warm(Heat.Warm), Do.Show(Notice.On, Heat.Warm, smaller), Do.Wake(5_000),
            ),
            desk.heat(Heat.Warm, now).orders(),
        )
        assertTrue(Do.OpenCamera(front, smaller.copy(fps = 15)) in desk.heat(Heat.Hot, now))
        assertEquals(emptyList<Do>(), desk.heat(Heat.Hot, now))
        assertTrue(Do.OpenCamera(front, small) in desk.heat(Heat.Fine, now))
    }

    @Test
    fun too_hot_goes_off_and_cool_again_comes_back() {
        live()
        assertEquals(
            listOf(Do.CloseCamera, Do.Disconnect(CameraNo.TooHot), Do.Show(Notice.Hot), Do.Wake(null)),
            desk.heat(Heat.Critical, now).orders(),
        )
        assertEquals(emptyList<Do>(), desk.heat(Heat.Hot, now))
        assertTrue(Do.Connect(7) in desk.heat(Heat.Warm, now))
    }

    @Test
    fun too_hot_from_the_start() {
        ready()
        assertEquals(
            listOf(Do.SayNo(7, CameraNo.TooHot), Do.Show(Notice.Hot), Do.Wake(null)), call(7, heat = Heat.Critical),
        )
    }
}
