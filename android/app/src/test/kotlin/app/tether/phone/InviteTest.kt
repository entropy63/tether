package app.tether.phone

import android.graphics.Bitmap
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Canvas
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.drawscope.CanvasDrawScope
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.lifecycle.Lifecycle
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.Invite
import app.tether.phone.link.InviteFeed
import app.tether.phone.link.InvitePort
import app.tether.phone.link.InviteStop
import app.tether.phone.link.InviteUi
import app.tether.phone.link.LinkCode
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.ui.settings.AddDevice
import app.tether.phone.ui.settings.AddDeviceTile
import app.tether.phone.ui.settings.addDevice
import app.tether.phone.ui.setup.InvitePage
import app.tether.phone.ui.setup.decodeQr
import app.tether.phone.ui.setup.drawQr
import app.tether.phone.ui.setup.mayRetry
import app.tether.phone.ui.setup.qrSquares
import app.tether.phone.ui.setup.stopText
import app.tether.phone.ui.setup.timeText
import app.tether.phone.ui.theme.TetherTheme
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** A made-up code, as long as a real one. */
val SampleCode: String = codeFor("My-PC", "MADE-UP-SECRET-FOR-PICTURES-ONLY-0000000000").let {
    "$it${it.removePrefix("tether1:").take(90)}"
}

/** A PC that says what the test tells it to. */
private class FakeInvitePc : InvitePort {
    val calls = CopyOnWriteArrayList<String>()
    val answers = LinkedBlockingQueue<Answer<Invite>>()
    var opens: Answer<Long> = Answer.Ok(3)
    @Volatile private var cut = false

    private fun next(call: String): Answer<Invite> {
        calls += call
        val end = System.currentTimeMillis() + 20_000
        while (!cut && System.currentTimeMillis() < end) answers.poll(5, TimeUnit.MILLISECONDS)?.let { return it }
        return Answer.Error(LinkCode.Unreachable)
    }

    override fun open(): Answer<Long> = opens.also { calls += "open" }
    override fun invite(handle: Long) = next("invite $handle")
    override fun wait(handle: Long, secs: Int) = next("wait $secs")
    override fun answer(handle: Long, id: Long, allow: Boolean) = next("answer $id $allow")
    override fun cut(handle: Long) {
        cut = true
        calls += "cut $handle"
    }

    fun says(what: Invite) {
        answers += Answer.Ok(what)
    }
}

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class InviteTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val pc = FakeInvitePc()
    @Volatile private var now = 1_000L
    private val feed = InviteFeed(pc, { now }, lookMs = 5)

    @After
    fun stop() = feed.stop()

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 10_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what, ${feed.ui.value}, ${pc.calls}" }
            Thread.sleep(5)
        }
    }

    private fun shown() {
        pc.says(Invite.Shown(SampleCode, 120))
        feed.start()
        until("the code") { feed.ui.value is InviteUi.Code }
    }

    private fun asked(becomes: String? = null) {
        shown()
        pc.says(Invite.Asks(9, "Tablet", becomes, 60))
        until("the question") { feed.ui.value is InviteUi.Question }
    }

    // The words on the wire.

    @Test
    fun it_reads_what_the_pc_says() {
        fun read(ok: String) = (Answers.invite("""{"ok":$ok}""") as Answer.Ok).value
        val shown = read("""{"is":"shown","code":"tether1:x","secs":120}""") as Invite.Shown
        assertEquals("tether1:x" to 120L, shown.code to shown.secs)
        assertEquals(Invite.Open(9), read("""{"is":"open","secs":9}"""))
        assertEquals(
            Invite.Asks(3, "Phone", "Phone 2", 60),
            read("""{"is":"asks","id":3,"name":"Phone","becomes":"Phone 2","secs":60}"""),
        )
        assertEquals(Invite.Asks(3, "Tablet", null, 60), read("""{"is":"asks","id":3,"name":"Tablet","secs":60}"""))
        assertEquals(Invite.Added("Tablet"), read("""{"is":"added","name":"Tablet"}"""))
        for (why in InviteStop.entries.filter { it.wire != null }) {
            assertEquals(Invite.Over(why), read("""{"is":"over","why":"${why.wire}"}"""))
            assertEquals(Invite.Over(why), read("""{"is":"no","why":"${why.wire}"}"""))
        }
        // Words of a newer PC.
        assertEquals(Invite.Over(InviteStop.Failed), read("""{"is":"over","why":"raining"}"""))
        assertEquals(Answer.Error(LinkCode.Protocol), Answers.invite("""{"ok":{"is":"asks"}}"""))
    }

    @Test
    fun an_old_pc_says_nothing_of_it_and_the_last_state_keeps_it() {
        fun state(json: String) = (Answers.state("""{"ok":$json}""") as Answer.Ok).value
        assertNull(state("{}").invite)
        assertEquals(true, state("""{"invite":true}""").invite)
        for (invite in listOf(null, true, false)) {
            val state = PcState(invite = invite)
            assertEquals(invite, state(state.toJson()).invite)
        }
    }

    @Test
    fun the_code_is_never_printed() {
        val all = "${Invite.Shown(SampleCode, 1)} ${InviteUi.Code(SampleCode, 1)}"
        assertFalse(SampleCode.take(16) in all)
    }

    // The feed.

    @Test
    fun it_asks_once_and_lets_the_device_in_on_the_same_connection() {
        asked(becomes = "Tablet 2")
        assertEquals(InviteUi.Question(9, "Tablet", "Tablet 2", 61_000), feed.ui.value)
        feed.answer(8, true)
        assertFalse((feed.ui.value as InviteUi.Question).answered)
        feed.answer(9, true)
        // The first answer counts.
        feed.answer(9, false)
        assertTrue((feed.ui.value as InviteUi.Question).answered)
        // It was just looking.
        pc.says(Invite.Asks(9, "Tablet", "Tablet 2", 50))
        until("told") { "answer 9 true" in pc.calls }
        pc.says(Invite.Added("Tablet 2"))
        until("added") { feed.ui.value == InviteUi.Added("Tablet 2") }
        until("closed") { "cut 3" in pc.calls }
        assertEquals(1, pc.calls.count { it.startsWith("invite") })
        assertFalse(pc.calls.any { it == "answer 9 false" })
        feed.stop()
        assertEquals("stays", InviteUi.Added("Tablet 2"), feed.ui.value)
    }

    @Test
    fun a_no_and_every_end_the_pc_can_name() {
        asked()
        feed.answer(9, false)
        pc.says(Invite.Asks(9, "Tablet", null, 50))
        until("told") { "answer 9 false" in pc.calls }
        pc.says(Invite.Over(InviteStop.Declined))
        until("over") { feed.ui.value == InviteUi.Over(InviteStop.Declined) }
        val busy = FakeInvitePc()
        busy.says(Invite.Over(InviteStop.Busy))
        val second = InviteFeed(busy, { now })
        second.start()
        until("busy") { second.ui.value == InviteUi.Over(InviteStop.Busy) }
        until("closed") { busy.calls.toList() == listOf("open", "invite 3", "cut 3") }
    }

    @Test
    fun leaving_ends_the_code_and_the_connection() {
        shown()
        feed.stop()
        assertEquals(InviteUi.Over(InviteStop.Closed), feed.ui.value)
        assertTrue("cut 3" in pc.calls)
        val calls = pc.calls.count { it != "cut 3" }
        // For good.
        feed.start()
        Thread.sleep(50)
        assertEquals(calls, pc.calls.count { it != "cut 3" })
        assertEquals(InviteUi.Over(InviteStop.Closed), feed.ui.value)
    }

    @Test
    fun a_lost_connection_is_not_tried_again() {
        shown()
        pc.answers += Answer.Error(LinkCode.Unreachable)
        until("lost") { feed.ui.value == InviteUi.Over(InviteStop.Lost) }
        Thread.sleep(50)
        assertEquals(1, pc.calls.count { it == "open" })
    }

    @Test
    fun lost_after_the_yes_it_does_not_say_no() {
        asked()
        feed.answer(9, true)
        pc.answers += Answer.Error(LinkCode.Unreachable)
        until("unsure") { feed.ui.value == InviteUi.Over(InviteStop.Unsure) }
    }

    @Test
    fun without_the_pc_there_is_no_code() {
        for ((code, why) in listOf(
            LinkCode.Unreachable to InviteStop.Unreachable, LinkCode.NoAway to InviteStop.Unreachable,
            LinkCode.NotPaired to InviteStop.NotPaired,
        )) {
            val none = FakeInvitePc().apply { opens = Answer.Error(code) }
            val feed = InviteFeed(none, { now })
            feed.start()
            until("no") { feed.ui.value == InviteUi.Over(why) }
            assertEquals(listOf("open"), none.calls.toList())
        }
    }

    // The code itself.

    private fun drawn(text: String, side: Int): Bitmap {
        val image = ImageBitmap(side, side)
        CanvasDrawScope().draw(Density(2f), LayoutDirection.Ltr, Canvas(image), Size(side.toFloat(), side.toFloat())) {
            drawQr(qrSquares(text))
        }
        return image.asAndroidBitmap()
    }

    @Test
    fun the_scanner_of_the_other_device_reads_what_is_drawn() {
        val long = codeFor("x".repeat(40), "y".repeat(43)) + "Zm9v".repeat(60)
        for (text in listOf(codeFor("My-PC"), SampleCode, long)) {
            for (side in listOf(400, 660, 921, 1_376)) {
                val picture = drawn(text, side)
                assertEquals("$side", text, decodeQr(luminance(picture), side, side, side))
                // The white edge, all the way round.
                for (i in 0 until side) {
                    for ((x, y) in listOf(i to 0, i to side - 1, 0 to i, side - 1 to i)) {
                        assertEquals(android.graphics.Color.WHITE, picture.getPixel(x, y))
                    }
                }
            }
        }
    }

    // The page.

    private var page by mutableStateOf(true)
    private var again = 0
    private var closed = 0

    private fun page() {
        compose.setContent {
            TetherTheme(dark = true) { if (page) InvitePage(feed, { now }, { again++ }, { closed++ }) }
        }
        compose.waitForIdle()
    }

    private fun secret() =
        compose.activity.window.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE != 0

    private fun see(text: String) = compose.waitUntil(text, 10_000) {
        runCatching { compose.onNodeWithText(text).assertExists() }.isSuccess
    }

    @Test
    fun the_page_shows_the_code_the_time_and_then_the_question() {
        assertFalse(secret())
        pc.says(Invite.Shown(SampleCode, 120))
        page()
        see("Works for 2:00")
        assertTrue(secret())
        compose.onNodeWithTag("code").assertExists()
        compose.onNodeWithText(
            "Open Tether on the other device and scan this. Both must be on your home Wi-Fi.",
        ).assertExists()
        now += 35_000
        compose.mainClock.advanceTimeBy(2_000)
        see("Works for 1:25")
        compose.mainClock.autoAdvance = false
        pc.says(Invite.Asks(9, "Phone", "Phone 2", 60))
        until("the question") { feed.ui.value is InviteUi.Question }
        compose.mainClock.advanceTimeBy(100)
        compose.onNodeWithText("Allow Phone?").assertExists()
        compose.onNodeWithTag("code").assertDoesNotExist()
        compose.onNodeWithText("Allow it only if it is yours.", substring = true).assertExists()
        compose.onNodeWithText("This one becomes Phone 2.", substring = true).assertExists()
        // A tap that was meant for Cancel is no answer.
        compose.onNodeWithText("Allow").assertIsNotEnabled()
        compose.onNodeWithText("Don't allow").assertIsNotEnabled()
        compose.mainClock.advanceTimeBy(700)
        compose.onNodeWithText("Don't allow").assertIsEnabled()
        compose.onNodeWithText("Allow").performClick()
        compose.mainClock.autoAdvance = true
        pc.says(Invite.Added("Phone 2"))
        see("Phone 2 is added.")
        compose.onNodeWithText("Done").performClick()
        assertEquals(1, closed)
        page = false
        compose.waitForIdle()
        assertFalse("screenshots work again", secret())
    }

    @Test
    fun cancel_closes_and_a_new_code_is_asked_for_outside() {
        pc.says(Invite.Shown(SampleCode, 120))
        page()
        see("Works for 2:00")
        compose.onNodeWithText("Cancel").performClick()
        assertEquals(1, closed)
        pc.says(Invite.Over(InviteStop.Expired))
        see("The time is up. No device scanned the code.")
        compose.onNodeWithText("Show a new code").performClick()
        assertEquals(1, again)
        assertEquals("not by itself", 1, pc.calls.count { it == "open" })
    }

    @Test
    fun the_code_ends_when_the_page_or_the_app_is_left() {
        pc.says(Invite.Shown(SampleCode, 120))
        page()
        see("Works for 2:00")
        compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        until("cut") { "cut 3" in pc.calls }
        assertEquals(InviteUi.Over(InviteStop.Closed), feed.ui.value)
        // The recent apps list may take its picture late.
        assertTrue(secret())
        compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        see("The code ended because you left this page.")
        compose.onNodeWithTag("code").assertDoesNotExist()
    }

    @Test
    fun every_end_has_its_words() {
        assertEquals(InviteStop.entries.size, InviteStop.entries.map(::stopText).toSet().size)
        assertFalse(mayRetry(InviteStop.TooOften) || mayRetry(InviteStop.Unsure))
        assertTrue(mayRetry(InviteStop.Expired) && mayRetry(InviteStop.Busy))
        assertEquals(listOf("2:00", "1:05", "0:00"), listOf(120L, 65L, 0L).map(::timeText))
    }

    // The tile.

    @Test
    fun the_tile_is_there_only_where_the_pc_can_do_it() {
        fun link(phase: Phase, now: PcState?, last: PcState? = now) = LinkUi(phase, "My-PC", now, last)
        val can = PcState(invite = true)
        assertNull(addDevice(link(Phase.Online, PcState()), true))
        assertNull(addDevice(link(Phase.Off, null), true))
        assertEquals(AddDevice.Ready, addDevice(link(Phase.Online, can), true))
        assertEquals(AddDevice.Away, addDevice(link(Phase.Online, PcState(invite = false)), true))
        assertEquals(AddDevice.Offline, addDevice(link(Phase.Off, null, can), true))
        assertEquals(AddDevice.NoLock, addDevice(link(Phase.Online, can), false))
        // The PC was changed for an older one.
        assertNull(addDevice(link(Phase.Online, PcState(), can), true))

        var pressed = 0
        var state by mutableStateOf(AddDevice.Ready)
        compose.setContent { TetherTheme(dark = true) { AddDeviceTile(state) { pressed++ } } }
        compose.onNodeWithText("Show the code").performClick()
        assertEquals(1, pressed)
        for (no in AddDevice.entries - AddDevice.Ready) {
            state = no
            compose.waitForIdle()
            compose.onNodeWithText(no.text).assertExists()
            compose.onNodeWithTag("add device").assertDoesNotExist()
        }
    }
}

/** What the camera's analyzer gets of [picture]: one byte of brightness for each point. */
internal fun luminance(picture: Bitmap): ByteArray {
    val points = IntArray(picture.width * picture.height)
    picture.getPixels(points, 0, picture.width, 0, 0, picture.width, picture.height)
    return ByteArray(points.size) {
        val p = points[it]
        (((p shr 16 and 255) * 77 + (p shr 8 and 255) * 151 + (p and 255) * 28) shr 8).toByte()
    }
}
