@file:OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)

package app.tether.phone

import app.tether.phone.input.InputEvent
import app.tether.phone.input.InputEvent.Button
import app.tether.phone.input.InputEvent.Click
import app.tether.phone.input.InputEvent.Key
import app.tether.phone.input.InputEvent.Move
import app.tether.phone.input.InputEvent.Scroll
import app.tether.phone.input.InputEvent.Text
import app.tether.phone.input.InputPort
import app.tether.phone.input.InputQueue
import app.tether.phone.input.InputSession
import app.tether.phone.input.Limits
import app.tether.phone.input.MouseButton.Left
import app.tether.phone.input.MouseButton.Right
import app.tether.phone.input.PcKey
import app.tether.phone.input.PointerSpeed
import app.tether.phone.input.Touchpad
import app.tether.phone.input.Typing
import app.tether.phone.input.toJson
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.Blocked
import app.tether.phone.link.LinkCode
import app.tether.phone.ui.keys.blockedMessage
import kotlinx.coroutines.flow.launchIn
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class QueueTest {
    private fun queue(vararg events: InputEvent) = InputQueue().apply { events.forEach(::add) }

    @Test
    fun moves_and_scrolls_that_pile_up_become_one() {
        val queue = queue(Move(1, 2), Move(3, -1), Move(-1, 4), Scroll(40), Scroll(30))
        assertEquals(listOf(Move(3, 5), Scroll(70)), queue.take())
        assertTrue(queue.isEmpty)
    }

    @Test
    fun a_thousand_moves_do_not_make_a_queue() {
        val queue = InputQueue()
        repeat(1_000) { queue.add(Move(1, 0)) }
        assertEquals(listOf<InputEvent>(Move(1_000, 0)), queue.take())
        assertTrue(queue.isEmpty)
    }

    @Test
    fun what_cancels_out_is_not_sent_and_the_order_of_the_rest_stays() {
        assertTrue(queue(Move(5, 5), Move(-5, -5), Scroll(10), Scroll(-10)).take().isEmpty())
        val queue = queue(Move(1, 0), Button(Left, true), Move(1, 0), Move(1, 0), Button(Left, false), Move(2, 0))
        assertEquals(
            listOf(Move(1, 0), Button(Left, true), Move(2, 0), Button(Left, false), Move(2, 0)),
            queue.take(),
        )
    }

    @Test
    fun a_move_never_goes_past_the_limit() {
        val queue = queue(Move(Limits.MOVE, 0), Move(10, 0), Scroll(Limits.SCROLL), Scroll(1), Move(99_999, -99_999))
        assertEquals(
            listOf(
                Move(Limits.MOVE, 0), Move(10, 0), Scroll(Limits.SCROLL), Scroll(1),
                Move(Limits.MOVE, -Limits.MOVE),
            ),
            queue.take(),
        )
    }

    @Test
    fun a_long_paste_is_cut_between_characters() {
        // Each of these is one character in two halves.
        val smiles = "\uD83D\uDE00".repeat(700)
        val queue = queue(Text("a"), Text(smiles), Key(PcKey.Enter))
        val first = queue.take()
        val second = queue.take()
        val typed = (first + second).filterIsInstance<Text>()
        assertEquals("a$smiles", typed.joinToString("") { it.text })
        typed.forEach {
            assertTrue(it.text.codePointCount(0, it.text.length) <= Limits.TEXT)
            assertFalse(it.text.last().isHighSurrogate())
        }
        assertEquals(Limits.TEXT, typed[0].text.codePointCount(0, typed[0].text.length))
        assertEquals(Key(PcKey.Enter), second.last())
        assertTrue(queue.isEmpty)
    }

    @Test
    fun a_message_holds_no_more_than_128_events() {
        val queue = InputQueue()
        repeat(300) { queue.add(Key(PcKey.Backspace)) }
        assertEquals(listOf(128, 128, 44), List(3) { queue.take().size })
    }

    @Test
    fun the_json_is_what_the_core_reads() {
        val events = listOf(
            Move(3, -1), Scroll(120), Button(Left, true), Click(Right), Key(PcKey.Escape), Text("a\"b"),
        )
        assertEquals(
            """[{"do":"move","dx":3,"dy":-1},{"do":"scroll","dy":120},""" +
                """{"do":"button","button":"left","down":true},{"do":"click","button":"right"},""" +
                """{"do":"key","key":"escape"},{"do":"text","text":"a\"b"}]""",
            events.toJson(),
        )
        assertEquals("[]", emptyList<InputEvent>().toJson())
    }

    @Test
    fun typed_text_does_not_print_itself() {
        assertFalse(listOf(Text("secret words")).toString().contains("secret"))
    }
}

class TypingTest {
    private val back = Key(PcKey.Backspace)
    private val enter = Key(PcKey.Enter)

    /** What the PC ends up with, if it starts with nothing and does as told. */
    private fun replay(vararg states: String): String {
        var pc = ""
        states.toList().zipWithNext().forEach { (before, after) ->
            Typing.events(before, after).forEach { event ->
                when (event) {
                    is Text -> pc += event.text
                    Key(PcKey.Backspace) -> pc = pc.substring(0, pc.offsetByCodePoints(pc.length, -1))
                    Key(PcKey.Enter) -> pc += "\n"
                    else -> Unit
                }
            }
        }
        return pc
    }

    @Test
    fun composing_adds_one_letter_at_a_time() {
        assertEquals(listOf(Text("h")), Typing.events("", "h"))
        assertEquals(listOf(Text("e")), Typing.events("h", "he"))
        assertEquals("hello", replay("", "h", "he", "hel", "hell", "hello"))
    }

    @Test
    fun autocorrect_takes_back_and_retypes_only_what_changed() {
        assertEquals(listOf(back, back, Text("he ")), Typing.events("teh", "the "))
        assertEquals("the end", replay("", "teh", "the ", "the end"))
    }

    @Test
    fun arabic_is_typed_and_corrected_a_code_point_at_a_time() {
        assertEquals(listOf(Text("مرحبا")), Typing.events("", "مرحبا"))
        // A vowel mark is a code point of its own.
        assertEquals(listOf(back), Typing.events("م\u064F", "م"))
        assertEquals(listOf(back, Text("ى")), Typing.events("علي", "على"))
        assertEquals("مرحبا بك", replay("", "مر", "مرحب", "مرحبا", "مرحبا ", "مرحبا بك"))
    }

    @Test
    fun an_emoji_is_one_backspace_and_never_half_typed() {
        assertEquals(listOf(Text("😀")), Typing.events("", "😀"))
        assertEquals(listOf(back), Typing.events("a😀", "a"))
        // These two share their first half.
        assertEquals(listOf(back, Text("😁")), Typing.events("😀", "😁"))
        assertEquals("ok 👍", replay("", "ok ", "ok 👎", "ok 👍"))
        assertTrue(Typing.events("", "\uD83D").isEmpty())
    }

    @Test
    fun new_lines_and_tabs_are_keys_and_control_characters_are_left_out() {
        assertEquals(
            listOf(Text("a"), enter, Text("b"), Key(PcKey.Tab), Text("c"), enter),
            Typing.events("", "a\r\nb\tc\n"),
        )
        assertEquals(listOf(Text("ab")), Typing.events("", "a\u0000\u0007\u007F\u0085b"))
        // And so are not taken back either.
        assertTrue(Typing.events("a\u0000", "a").isEmpty())
        assertEquals(listOf(back), Typing.events("a\n", "a"))
    }

    @Test
    fun nothing_changed_sends_nothing() {
        assertTrue(Typing.events("same", "same").isEmpty())
    }
}

class TouchpadTest {
    private val sent = mutableListOf<InputEvent>()
    private var timer: (() -> Unit)? = null
    private var drags = 0
    private val pad = Touchpad(
        out = { sent.add(it) },
        later = { _, run ->
            timer = run
            ({ timer = null })
        },
        dragStarted = { drags++ },
    )

    private fun timePasses() {
        val run = timer
        timer = null
        run?.invoke()
    }

    private fun tap(at: Long, id: Long = 1) {
        pad.down(id, 100f, 100f, at)
        pad.up(id, at + 50)
    }

    @Test
    fun a_drag_moves_the_pointer_and_clicks_nothing() {
        pad.down(1, 0f, 0f, 0)
        pad.move(1, 3f, 0f, 10)
        assertTrue("still within the slop", sent.isEmpty())
        pad.move(1, 20f, 0f, 20)
        pad.move(1, 40f, 10f, 30)
        pad.up(1, 40)
        timePasses()
        assertTrue(sent.all { it is Move })
        val moves = sent.filterIsInstance<Move>()
        assertTrue(moves.sumOf { it.dx } > 40)
        assertTrue(moves.sumOf { it.dy } > 0)
    }

    @Test
    fun a_fast_finger_goes_further_than_a_slow_one() {
        assertEquals(PointerSpeed.SLOW, PointerSpeed.gain(0.05f), 0.001f)
        assertEquals(PointerSpeed.FAST, PointerSpeed.gain(5f), 0.001f)
        assertTrue(PointerSpeed.gain(0.8f) in 2f..3f)
        // Small slow steps are not lost: they add up.
        val speed = PointerSpeed()
        val far = (1..100).sumOf { speed.move(0.3f, 0f, 16)?.dx ?: 0 }
        assertTrue(far in 34..37)
    }

    @Test
    fun a_tap_is_a_left_click() {
        tap(0)
        assertTrue(sent.isEmpty())
        timePasses()
        assertEquals(listOf<InputEvent>(Click(Left)), sent)
    }

    @Test
    fun two_taps_are_two_clicks() {
        tap(0)
        tap(120)
        assertEquals(listOf<InputEvent>(Click(Left), Click(Left)), sent)
        assertNull(timer)
    }

    @Test
    fun tap_then_drag_holds_the_button_without_clicking_first() {
        tap(0)
        pad.down(2, 100f, 100f, 120)
        pad.move(2, 130f, 100f, 150)
        pad.move(2, 160f, 100f, 180)
        pad.up(2, 200)
        timePasses()
        assertEquals(Button(Left, true), sent.first())
        assertEquals(Button(Left, false), sent.last())
        assertTrue(sent.drop(1).dropLast(1).all { it is Move })
        assertEquals(1, drags)
    }

    @Test
    fun a_long_press_clicks_nothing() {
        pad.down(1, 10f, 10f, 0)
        pad.up(1, 900)
        timePasses()
        assertTrue(sent.isEmpty())
    }

    @Test
    fun two_fingers_tapping_are_a_right_click() {
        pad.down(1, 50f, 50f, 0)
        pad.down(2, 90f, 50f, 20)
        pad.up(1, 100)
        pad.up(2, 110)
        timePasses()
        assertEquals(listOf<InputEvent>(Click(Right)), sent)
    }

    @Test
    fun two_fingers_dragging_scroll_with_the_content() {
        pad.down(1, 50f, 50f, 0)
        pad.down(2, 90f, 50f, 10)
        for (step in 1..6) {
            pad.move(1, 50f, 50f + step * 10, 10L + step * 16)
            pad.move(2, 90f, 50f + step * 10, 10L + step * 16)
        }
        pad.up(1, 200)
        pad.up(2, 210)
        assertTrue(sent.all { it is Scroll })
        // Fingers down, content down: the wheel turns away from the person.
        val turned = sent.filterIsInstance<Scroll>().sumOf { it.dy }
        assertTrue("turned $turned", turned in 180..260)
    }

    @Test
    fun a_drag_that_the_screen_takes_away_lets_go() {
        tap(0)
        pad.down(2, 100f, 100f, 120)
        pad.move(2, 140f, 100f, 150)
        pad.cancel()
        assertEquals(Button(Left, false), sent.last())
        assertNull(timer)
    }
}

/** The pretend session: what was sent, and what goes wrong. */
private class FakePort : InputPort {
    val messages = mutableListOf<String>()
    var opens = 0
    var closes = 0
    var fail: LinkCode? = null
    var failOnce: LinkCode? = null
    var blocked: Blocked? = null
    var openFails = false
    /** Runs while a message is on its way. */
    var meanwhile: (() -> Unit)? = null

    override fun open(): Answer<Long> {
        if (openFails) return Answer.Error(LinkCode.Unreachable)
        opens++
        return Answer.Ok(opens.toLong())
    }

    override fun send(handle: Long, events: String): Answer<Blocked?> {
        messages.add(events)
        meanwhile?.also { meanwhile = null }?.invoke()
        val error = failOnce?.also { failOnce = null } ?: fail
        return error?.let { Answer.Error(it) } ?: Answer.Ok(blocked)
    }

    override fun close(handle: Long) {
        closes++
    }
}

class InputSessionTest {
    private val port = FakePort()
    private var lost = 0

    private fun test(block: suspend TestScope.(InputSession) -> Unit) = runTest {
        val io = StandardTestDispatcher(testScheduler)
        val session = InputSession(port, backgroundScope, io) { testScheduler.currentTime }
        session.lost.onEach { lost++ }.launchIn(backgroundScope)
        runCurrent()
        block(session)
        session.close()
        runCurrent()
    }

    private fun json(vararg events: InputEvent) = events.toList().toJson()

    @Test
    fun what_happens_while_a_message_is_on_its_way_goes_into_the_next_one() = test { session ->
        port.meanwhile = { repeat(50) { session.send(listOf(Move(1, 1))) } }
        session.send(listOf(Move(5, 0)))
        runCurrent()
        assertEquals(listOf(json(Move(5, 0)), json(Move(50, 50))), port.messages)
    }

    @Test
    fun a_held_button_is_kept_alive_every_second_and_released_on_close() = test { session ->
        session.send(listOf(Button(Left, true)))
        runCurrent()
        advanceTimeBy(3_500)
        assertEquals(listOf(json(Button(Left, true)), "[]", "[]", "[]"), port.messages)
        session.close()
        runCurrent()
        assertEquals(json(Button(Left, false)), port.messages.last())
        assertEquals(1, port.closes)
        assertTrue(session.finished)
    }

    @Test
    fun an_idle_session_says_it_is_there_now_and_then() = test { _ ->
        advanceTimeBy(29_000)
        assertTrue(port.messages.isEmpty())
        advanceTimeBy(32_000)
        assertEquals(listOf("[]", "[]"), port.messages)
    }

    @Test
    fun leaving_the_app_releases_every_button() = test { session ->
        session.send(listOf(Button(Left, true), Button(Right, true)))
        runCurrent()
        session.releaseAll()
        runCurrent()
        assertEquals(json(Button(Left, false), Button(Right, false)), port.messages.last())
        // The finger lifting afterwards releases nothing twice.
        session.send(listOf(Button(Left, false)))
        runCurrent()
        assertEquals(2, port.messages.size)
    }

    @Test
    fun closing_drops_what_still_waits_but_still_releases() = test { session ->
        session.send(listOf(Button(Left, true)))
        runCurrent()
        port.meanwhile = {
            session.send(listOf(Text("never sent")))
            session.close()
        }
        session.send(listOf(Move(1, 0)))
        runCurrent()
        assertEquals(json(Button(Left, false)), port.messages.last())
        assertFalse(port.messages.any { "never sent" in it })
        session.send(listOf(Click(Left)))
        runCurrent()
        assertFalse(port.messages.any { "click" in it })
    }

    @Test
    fun text_and_clicks_are_never_sent_again_after_a_failure() = test { session ->
        port.fail = LinkCode.Unreachable
        port.meanwhile = { session.send(listOf(Click(Right))) }
        session.send(listOf(Text("hello"), Click(Left)))
        runCurrent()
        port.fail = null
        advanceTimeBy(10_000)
        session.send(listOf(Move(1, 0)))
        runCurrent()
        assertEquals(listOf(json(Text("hello"), Click(Left)), json(Move(1, 0))), port.messages)
        assertEquals(1, lost)
        // A new session took the dead one's place.
        assertEquals(2, port.opens)
    }

    @Test
    fun a_dropped_link_forgets_held_buttons() = test { session ->
        session.send(listOf(Button(Left, true)))
        runCurrent()
        port.fail = LinkCode.Unreachable
        advanceTimeBy(1_100)
        port.fail = null
        advanceTimeBy(5_000)
        // The PC lets go by itself when the connection ends; nothing is sent after it.
        assertEquals(listOf(json(Button(Left, true)), "[]"), port.messages)
    }

    @Test
    fun a_refusal_on_a_live_session_releases_and_drops_the_rest() = test { session ->
        session.send(listOf(Button(Left, true)))
        runCurrent()
        port.failOnce = LinkCode.Failed
        port.meanwhile = { session.send(listOf(Text("behind it"))) }
        session.send(listOf(Move(1, 0)))
        runCurrent()
        assertEquals(
            listOf(json(Button(Left, true)), json(Move(1, 0)), json(Button(Left, false))),
            port.messages,
        )
        // The session stays.
        assertEquals(1, port.opens)
        assertEquals(1, lost)
    }

    @Test
    fun nothing_is_kept_for_a_pc_that_cannot_be_reached() = runTest {
        port.openFails = true
        val io = StandardTestDispatcher(testScheduler)
        val session = InputSession(port, backgroundScope, io) { testScheduler.currentTime }
        session.lost.onEach { lost++ }.launchIn(backgroundScope)
        runCurrent()
        session.send(listOf(Text("typed while away")))
        runCurrent()
        port.openFails = false
        advanceTimeBy(10_000)
        assertTrue(port.messages.isEmpty())
        assertEquals(1, lost)
        assertTrue(session.ui.value.connected)
        session.close()
        runCurrent()
    }

    @Test
    fun the_pc_says_when_windows_will_not_take_it() = test { session ->
        port.blocked = Blocked.AdminWindow
        session.send(listOf(Click(Left)))
        runCurrent()
        assertEquals(Blocked.AdminWindow, session.ui.value.blocked)
        port.blocked = null
        session.send(listOf(Click(Left)))
        runCurrent()
        assertNull(session.ui.value.blocked)
    }

    @Test
    fun blocked_answers_read_and_say_it_plainly() {
        assertEquals(Answer.Ok(null), Answers.input("""{"ok":{"blocked":null}}"""))
        assertEquals(Answer.Ok(Blocked.LockScreen), Answers.input("""{"ok":{"blocked":"lock_screen"}}"""))
        assertEquals(Answer.Error(LinkCode.Unreachable), Answers.input("""{"error":"unreachable"}"""))
        assertEquals(
            "Windows doesn't allow this on administrator windows",
            blockedMessage((Answers.input("""{"ok":{"blocked":"admin_window"}}""") as Answer.Ok).value!!),
        )
        assertEquals("Windows doesn't allow this on the lock screen", blockedMessage(Blocked.LockScreen))
    }
}
