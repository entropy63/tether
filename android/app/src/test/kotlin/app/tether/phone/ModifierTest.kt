@file:OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)

package app.tether.phone

import app.tether.phone.input.InputEvent
import app.tether.phone.input.InputEvent.Button
import app.tether.phone.input.InputEvent.Click
import app.tether.phone.input.InputEvent.Hold
import app.tether.phone.input.InputEvent.Key
import app.tether.phone.input.InputEvent.Move
import app.tether.phone.input.InputEvent.Scroll
import app.tether.phone.input.InputEvent.Text
import app.tether.phone.input.InputPort
import app.tether.phone.input.InputSession
import app.tether.phone.input.Latch
import app.tether.phone.input.MouseButton.Left
import app.tether.phone.input.PcKey
import app.tether.phone.input.PcModifier.Alt
import app.tether.phone.input.PcModifier.Ctrl
import app.tether.phone.input.PcModifier.Shift
import app.tether.phone.input.PcModifier.Win
import app.tether.phone.input.toJson
import app.tether.phone.link.Answer
import app.tether.phone.link.Blocked
import app.tether.phone.link.LinkCode
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

private class Wire : InputPort {
    val messages = mutableListOf<String>()
    var closes = 0
    var fail: LinkCode? = null

    override fun open(): Answer<Long> = Answer.Ok(1)

    override fun send(handle: Long, events: String): Answer<Blocked?> {
        messages.add(events)
        return fail?.let { Answer.Error(it) } ?: Answer.Ok(null)
    }

    override fun close(handle: Long) {
        closes++
    }
}

class ModifierTest {
    private val wire = Wire()

    private fun test(block: suspend TestScope.(InputSession) -> Unit) = runTest {
        val io = StandardTestDispatcher(testScheduler)
        val session = InputSession(wire, backgroundScope, io) { testScheduler.currentTime }
        runCurrent()
        block(session)
        session.close()
        runCurrent()
    }

    private fun TestScope.sent(): String {
        runCurrent()
        return wire.messages.filter { it != "[]" }.also { wire.messages.clear() }.joinToString("\n")
    }

    private fun json(vararg events: InputEvent) = events.toList().toJson()

    private fun InputSession.latch(mod: app.tether.phone.input.PcModifier) = ui.value.mods[mod] ?: Latch.Off

    private fun key(c: String) = Key(PcKey.of(c)!!)

    private fun TestScope.twice(session: InputSession, mod: app.tether.phone.input.PcModifier) {
        session.tap(mod)
        advanceTimeBy(100)
        session.tap(mod)
    }

    @Test
    fun one_tap_is_for_the_next_key_only() = test { session ->
        session.tap(Ctrl)
        assertEquals(Latch.Once, session.latch(Ctrl))
        // Nothing is held on the PC until there is something to hold it for.
        assertEquals("", sent())
        session.send(listOf(Text("c")))
        assertEquals(json(Hold(Ctrl, true), key("c"), Hold(Ctrl, false)), sent())
        assertEquals(Latch.Off, session.latch(Ctrl))
        session.send(listOf(Text("c")))
        assertEquals(json(Text("c")), sent())
    }

    @Test
    fun two_quick_taps_lock_it_until_it_is_tapped_again() = test { session ->
        twice(session, Alt)
        assertEquals(Latch.Locked, session.latch(Alt))
        session.send(listOf(Key(PcKey.Tab)))
        assertEquals(json(Hold(Alt, true), Key(PcKey.Tab)), sent())
        // Still held: Windows keeps its switcher open. Said again in case the PC let go.
        session.send(listOf(Key(PcKey.Tab)))
        assertEquals(json(Hold(Alt, true), Key(PcKey.Tab)), sent())
        session.tap(Alt)
        assertEquals(json(Hold(Alt, false)), sent())
        assertEquals(Latch.Off, session.latch(Alt))
    }

    @Test
    fun a_slow_second_tap_takes_it_back() = test { session ->
        session.tap(Shift)
        advanceTimeBy(900)
        session.tap(Shift)
        assertEquals(Latch.Off, session.latch(Shift))
        assertEquals("", sent())
    }

    @Test
    fun they_combine() = test { session ->
        session.tap(Ctrl)
        session.tap(Shift)
        session.send(listOf(Key(PcKey.Escape)))
        assertEquals(
            json(Hold(Ctrl, true), Hold(Shift, true), Key(PcKey.Escape), Hold(Shift, false), Hold(Ctrl, false)),
            sent(),
        )
        session.tap(Win)
        session.send(listOf(Text("d")))
        assertEquals(json(Hold(Win, true), key("d"), Hold(Win, false)), sent())
    }

    @Test
    fun only_the_first_letter_of_a_longer_text_takes_a_single_tap() = test { session ->
        session.tap(Ctrl)
        session.send(listOf(Text("abc")))
        assertEquals(json(Hold(Ctrl, true), key("a"), Hold(Ctrl, false), Text("bc")), sent())
    }

    @Test
    fun the_same_key_in_arabic_or_with_a_capital_is_the_same_shortcut() = test { session ->
        twice(session, Ctrl)
        // The letters on the C, B and V keys of the PC's Arabic layout, and a capital.
        session.send(listOf(Text("ؤلاﻻرC")))
        val down = Hold(Ctrl, true)
        assertEquals(json(down, key("c"), down, key("b"), down, key("b"), down, key("v"), down, key("c")), sent())
    }

    @Test
    fun what_has_no_key_is_left_out_while_one_is_on() = test { session ->
        session.tap(Ctrl)
        session.send(listOf(Text("👋")))
        assertEquals("", sent())
        assertEquals(Latch.Once, session.latch(Ctrl))
    }

    @Test
    fun every_key_on_the_us_layout_has_a_name() {
        "abcdefghijklmnopqrstuvwxyz0123456789".forEach { assertEquals(it.toString(), PcKey.of(it.toString())!!.wire) }
        assertEquals("equals", PcKey.of("+")!!.wire)
        assertEquals("space", PcKey.of(" ")!!.wire)
        assertEquals("slash", PcKey.of("?")!!.wire)
        assertEquals("1", PcKey.of("١")!!.wire)
        assertNull(PcKey.of("é"))
    }

    @Test
    fun a_shortcut_does_not_print_itself() {
        assertEquals("Key", key("c").toString())
    }

    @Test
    fun a_click_takes_a_single_tap() = test { session ->
        session.tap(Ctrl)
        session.send(listOf(Move(3, 3)))
        assertEquals(json(Move(3, 3)), sent())
        assertEquals(Latch.Once, session.latch(Ctrl))
        session.send(listOf(Click(Left)))
        assertEquals(json(Hold(Ctrl, true), Click(Left), Hold(Ctrl, false)), sent())
    }

    @Test
    fun a_drag_keeps_it_until_the_button_is_let_go() = test { session ->
        session.tap(Shift)
        session.send(listOf(Button(Left, true)))
        assertEquals(json(Hold(Shift, true), Button(Left, true)), sent())
        session.send(listOf(Move(9, 0)))
        session.lifted()
        assertEquals(json(Move(9, 0)), sent())
        session.send(listOf(Button(Left, false)))
        assertEquals(json(Button(Left, false), Hold(Shift, false)), sent())
        assertEquals(Latch.Off, session.latch(Shift))
    }

    @Test
    fun a_scroll_keeps_it_until_the_finger_lifts() = test { session ->
        session.tap(Ctrl)
        session.send(listOf(Scroll(40)))
        session.send(listOf(Scroll(40)))
        assertEquals(json(Hold(Ctrl, true), Scroll(80)), sent())
        session.lifted()
        assertEquals(json(Hold(Ctrl, false)), sent())
        assertEquals(Latch.Off, session.latch(Ctrl))
    }

    @Test
    fun lifting_a_finger_that_used_nothing_keeps_the_single_tap() = test { session ->
        session.tap(Ctrl)
        session.lifted()
        assertEquals(Latch.Once, session.latch(Ctrl))
        assertEquals("", sent())
    }

    @Test
    fun the_start_menu_alone() = test { session ->
        twice(session, Win)
        session.start()
        assertEquals(json(Hold(Win, true), Hold(Win, false)), sent())
        assertEquals(Latch.Off, session.latch(Win))
    }

    @Test
    fun a_held_key_is_kept_alive_and_released_on_close() = test { session ->
        twice(session, Ctrl)
        session.send(listOf(Scroll(120)))
        sent()
        advanceTimeBy(3_500)
        assertEquals(listOf("[]", "[]", "[]"), wire.messages)
        session.close()
        assertEquals(json(Hold(Ctrl, false)), sent())
        assertEquals(1, wire.closes)
    }

    @Test
    fun leaving_the_app_releases_everything_and_turns_the_toggles_off() = test { session ->
        twice(session, Alt)
        session.tap(Shift)
        session.send(listOf(Button(Left, true)))
        sent()
        session.releaseAll()
        assertEquals(json(Button(Left, false), Hold(Shift, false), Hold(Alt, false)), sent())
        assertEquals(Latch.Off, session.latch(Alt))
        assertEquals(Latch.Off, session.latch(Shift))
    }

    @Test
    fun the_toggles_can_be_turned_off_without_ending_a_drag() = test { session ->
        twice(session, Ctrl)
        session.tap(Shift)
        session.send(listOf(Button(Left, true)))
        assertEquals(json(Hold(Ctrl, true), Hold(Shift, true), Button(Left, true)), sent())
        session.togglesOff()
        assertEquals(json(Hold(Shift, false), Hold(Ctrl, false)), sent())
        assertEquals(emptyMap<Any, Any>(), session.ui.value.mods)
        session.send(listOf(Move(3, 0), Button(Left, false)))
        assertEquals(json(Move(3, 0), Button(Left, false)), sent())
        // Nothing on: nothing to say.
        session.togglesOff()
        assertEquals("", sent())
    }

    @Test
    fun turning_the_toggles_off_leaves_a_pinch_its_ctrl() = test { session ->
        session.zoom.by(1)
        twice(session, Ctrl)
        sent()
        session.togglesOff()
        assertEquals("", sent())
        assertEquals(Latch.Off, session.latch(Ctrl))
        session.zoom.by(1)
        session.zoom.done()
        assertEquals(json(Scroll(120), Hold(Ctrl, false)), sent())
    }

    @Test
    fun a_dropped_connection_turns_the_toggles_off() = test { session ->
        twice(session, Ctrl)
        session.tap(Win)
        wire.fail = LinkCode.Unreachable
        session.send(listOf(Key(PcKey.Tab)))
        runCurrent()
        assertEquals(Latch.Off, session.latch(Ctrl))
        assertEquals(Latch.Off, session.latch(Win))
        wire.fail = null
    }

    @Test
    fun a_refused_message_releases_on_the_line_that_is_still_there() = test { session ->
        twice(session, Ctrl)
        wire.fail = LinkCode.Invalid
        session.send(listOf(Key(PcKey.Tab)))
        runCurrent()
        wire.fail = null
        assertEquals(json(Hold(Ctrl, false)), wire.messages.last())
        assertEquals(Latch.Off, session.latch(Ctrl))
    }

    @Test
    fun a_pinch_holds_ctrl_only_while_it_lasts() = test { session ->
        session.zoom.by(1)
        session.zoom.by(1)
        session.zoom.done()
        runCurrent()
        assertEquals(json(Hold(Ctrl, true), Scroll(240), Hold(Ctrl, false)), wire.messages.single())
        // Not zoomed at all: nothing to let go.
        session.zoom.done()
        runCurrent()
        assertEquals(1, wire.messages.size)
    }

    @Test
    fun a_ctrl_that_is_on_is_used_and_not_taken_away() = test { session ->
        session.tap(Ctrl); session.tap(Ctrl) // locked
        session.zoom.by(1)
        session.zoom.done()
        session.lifted()
        runCurrent()
        assertEquals(json(Hold(Ctrl, true), Scroll(120)), wire.messages.single())
        assertEquals(Latch.Locked, session.ui.value.mods[Ctrl])
    }

    @Test
    fun a_once_is_used_up_by_a_pinch() = test { session ->
        session.tap(Ctrl)
        session.zoom.by(-1)
        session.zoom.done()
        session.lifted()
        runCurrent()
        assertEquals(json(Hold(Ctrl, true), Scroll(-120), Hold(Ctrl, false)), wire.messages.single())
    }

    @Test
    fun another_toggle_leaves_two_fingers_to_scrolling() = test { session ->
        assertEquals(true, session.zoom.allowed())
        session.tap(Alt)
        assertEquals(false, session.zoom.allowed())
    }

    @Test
    fun a_link_lost_while_pinching_leaves_no_ctrl_behind() = test { session ->
        wire.fail = LinkCode.Unreachable
        session.zoom.by(1)
        runCurrent()
        wire.fail = null
        wire.messages.clear()
        advanceTimeBy(5_000)
        session.zoom.by(1)
        session.zoom.done()
        runCurrent()
        assertEquals(json(Hold(Ctrl, true), Scroll(120), Hold(Ctrl, false)), wire.messages.single())
    }

    @Test
    fun a_pinch_that_rests_keeps_its_ctrl_alive_and_lets_go_at_the_end() = test { session ->
        session.zoom.by(1)
        assertEquals(json(Hold(Ctrl, true), Scroll(120)), sent())
        // It is no toggle, so none is shown.
        assertEquals(Latch.Off, session.latch(Ctrl))
        advanceTimeBy(3_500)
        assertEquals(listOf("[]", "[]", "[]"), wire.messages)
        session.zoom.done()
        assertEquals(json(Hold(Ctrl, false)), sent())
    }

    @Test
    fun a_pinch_is_let_go_when_the_app_goes_or_the_session_closes() = test { session ->
        session.zoom.by(1)
        sent()
        session.releaseAll()
        assertEquals(json(Hold(Ctrl, false)), sent())
        // The fingers lifting afterwards release nothing twice.
        session.zoom.done()
        assertEquals("", sent())
        session.zoom.by(1)
        sent()
        session.close()
        session.zoom.by(1)
        session.zoom.done()
        assertEquals(json(Hold(Ctrl, false)), sent())
        assertEquals(false, session.zoom.allowed())
        assertEquals(1, wire.closes)
    }

    @Test
    fun a_pinch_that_was_refused_is_let_go_on_the_line_that_is_still_there() = test { session ->
        wire.fail = LinkCode.Invalid
        session.zoom.by(1)
        runCurrent()
        wire.fail = null
        assertEquals(json(Hold(Ctrl, false)), wire.messages.last())
        session.zoom.done()
        runCurrent()
        assertEquals(json(Hold(Ctrl, false)), wire.messages.last())
    }

    @Test
    fun a_ctrl_turned_on_during_a_pinch_stays_for_the_next_key() = test { session ->
        session.zoom.by(1)
        session.tap(Ctrl)
        session.zoom.done()
        assertEquals(json(Hold(Ctrl, true), Scroll(120)), sent())
        assertEquals(Latch.Once, session.latch(Ctrl))
        session.lifted()
        assertEquals(json(Hold(Ctrl, false)), sent())
    }
}
