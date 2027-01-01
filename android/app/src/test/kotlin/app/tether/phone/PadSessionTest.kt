package app.tether.phone

import app.tether.phone.input.pad.ButtonSize
import app.tether.phone.input.pad.GamepadLayout
import app.tether.phone.input.pad.PadButton
import app.tether.phone.input.pad.PadLink
import app.tether.phone.input.pad.PadNo
import app.tether.phone.input.pad.PadOpened
import app.tether.phone.input.pad.PadOutbox
import app.tether.phone.input.pad.PadPort
import app.tether.phone.input.pad.PadSession
import app.tether.phone.input.pad.PadState
import app.tether.phone.ui.pad.PadHands
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong

private const val MS = 1_000_000L

/** What is sent and when, on a clock of its own. */
class PadOutboxTest {
    private val box = PadOutbox()
    private var now = 1_000 * MS

    init {
        box.begin(now)
    }

    private fun set(state: PadState) = box.set(state.keys, state.sticks, now)
    private fun take(): PadState {
        box.take(now)
        return PadState(box.outKeys, box.outSticks)
    }

    /** What is sent in the next [millis]. */
    private fun sent(millis: Int): List<PadState> = buildList {
        repeat(millis) {
            if (box.wait(now) <= 0) add(take())
            now += MS
        }
    }

    @Test
    fun the_first_goes_at_once_and_then_every_50_ms() {
        assertEquals(1, sent(1).size)
        assertEquals(0, sent(49).size)
        assertEquals(20, sent(1_000).size)
    }

    @Test
    fun a_change_after_a_rest_goes_at_once_and_never_more_than_125_a_second() {
        sent(20)
        set(PadState(PadButton.A))
        assertTrue(box.wait(now) <= 0)
        assertEquals(PadState(PadButton.A), take())
        var count = 0
        repeat(1_000) {
            set(PadState(lx = it))
            count += sent(1).size
        }
        assertTrue("$count", count in 120..125)
    }

    @Test
    fun a_tap_of_3_ms_arrives_down_and_then_up() {
        sent(1)
        set(PadState(PadButton.A))
        now += 3 * MS
        set(PadState())
        assertEquals(listOf(PadState(PadButton.A), PadState()), sent(30))
        // Of a trigger, too, and with a stick that moves on meanwhile.
        set(PadState(rt = 255))
        set(PadState(lx = 500))
        assertEquals(listOf(PadState(rt = 255, lx = 500), PadState(lx = 500)), sent(30))
    }

    /** What is sent and at which millisecond, while the fingers do [what] at theirs. */
    private fun played(millis: Int, what: Map<Int, PadState>, stick: Boolean = false) = buildList {
        var held = PadState()
        for (ms in 0 until millis) {
            what[ms]?.let { held = it }
            if (ms in what || stick) set(if (stick) held.copy(lx = ms + 1) else held)
            if (box.wait(now) <= 0) add(ms to take())
            now += MS
        }
        for ((a, b) in zipWithNext()) assertTrue("more than 125 a second", b.first - a.first >= 8)
    }

    /** From when to when the PC was told what [has]. */
    private fun List<Pair<Int, PadState>>.times(has: (PadState) -> Boolean): List<IntRange> = buildList {
        var from = -1
        for ((ms, state) in this@times) {
            if (has(state) && from < 0) from = ms
            if (!has(state) && from >= 0) add(from until ms).also { from = -1 }
        }
        if (from >= 0) add(from..Int.MAX_VALUE)
    }

    private infix fun PadState.has(button: Int) = buttons and button != 0

    @Test
    fun a_press_is_told_for_20_ms_and_no_longer_than_it_lasts() {
        val tap = played(100, mapOf(10 to PadState(PadButton.A), 13 to PadState()))
        assertEquals(listOf(10 until 30), tap.times { it has PadButton.A })
        val press = played(100, mapOf(10 to PadState(PadButton.A), 55 to PadState()))
        assertEquals(listOf(10 until 55), press.times { it has PadButton.A })
    }

    @Test
    fun ten_taps_a_second_are_all_seen_by_a_game_that_looks_every_17_ms() {
        val fingers = buildMap {
            for (tap in 0 until 50) {
                put(tap * 100 + tap % 9, PadState(PadButton.A))
                put(tap * 100 + tap % 9 + 3, PadState())
            }
        }
        val sent = played(5_000, fingers, stick = true)
        assertTrue("${sent.size}", sent.size <= 625)
        for (first in 0 until 17) {
            val seen = IntArray(5)
            var down = false
            for (ms in first until 5_000 step 17) {
                val now = (sent.lastOrNull { it.first <= ms } ?: continue).second has PadButton.A
                if (now && !down) seen[ms / 1_000]++
                down = now
            }
            assertEquals("looking from $first", listOf(10, 10, 10, 10, 10), seen.toList())
        }
    }

    @Test
    fun let_go_and_pressed_again_the_gap_is_told_for_20_ms_too() {
        val x = PadState(PadButton.X)
        val sent = played(200, mapOf(10 to x, 15 to PadState(), 18 to x, 120 to PadState()))
        assertEquals(listOf(10 until 30, 50 until 120), sent.times { it has PadButton.X })
    }

    @Test
    fun nothing_queues_up_however_fast_a_finger_taps() {
        val fingers = buildMap { for (ms in 0 until 1_000 step 5) put(ms, PadState(if (ms % 10 == 0) PadButton.A else 0, rt = if (ms % 10 == 0) 255 else 0)) }
        val sent = played(1_200, fingers)
        for (times in listOf(sent.times { it has PadButton.A }, sent.times { it.rt > 0 })) {
            assertTrue("$times", times.size > 15 && times.all { it.last - it.first >= 19 } && times.last().last < 1_045)
            assertTrue("$times", times.zipWithNext { a, b -> b.first - a.last }.all { it >= 20 })
        }
    }

    @Test
    fun one_button_does_not_hold_up_another() {
        val (a, b) = PadButton.A to PadButton.B
        val sent = played(
            120, mapOf(10 to PadState(a), 13 to PadState(), 14 to PadState(b), 20 to PadState(b, lx = 900), 45 to PadState(lx = 900), 60 to PadState(a)),
        )
        // Its 20 ms are over at 30, and the pace allows the next message at 34.
        assertEquals(listOf(10 until 34, 60..Int.MAX_VALUE), sent.times { it has a })
        assertEquals(listOf(18 until 45), sent.times { it has b })
        assertEquals(26, sent.first { it.second.lx == 900 }.first)
    }

    @Test
    fun a_trigger_is_told_for_20_ms_as_well_and_eased_at_once() {
        val tap = played(100, mapOf(10 to PadState(rt = 255), 12 to PadState(), 14 to PadState(PadButton.A)))
        assertEquals(listOf(10 until 30), tap.times { it.rt == 255 })
        assertEquals(18, tap.first { it.second has PadButton.A }.first)
        played(50, mapOf(0 to PadState()))
        val eased = played(100, mapOf(10 to PadState(lt = 255), 14 to PadState(lt = 100), 20 to PadState()))
        assertEquals(listOf(10 until 18), eased.times { it.lt == 255 })
        assertEquals(listOf(18 until 30), eased.times { it.lt == 100 })
    }

    /** A thumb that rolls over the D-pad: the new side does not wait for the old one. */
    @Test
    fun the_other_side_of_the_dpad_takes_over_at_once() {
        val sent = played(100, mapOf(10 to PadState(PadButton.LEFT), 14 to PadState(PadButton.RIGHT)))
        assertEquals(listOf(10 until 18), sent.times { it has PadButton.LEFT })
        assertEquals(listOf(18..Int.MAX_VALUE), sent.times { it has PadButton.RIGHT })
    }

    @Test
    fun let_go_by_android_nothing_is_kept() {
        sent(20)
        set(PadState(PadButton.A, rt = 255))
        assertEquals(PadState(PadButton.A, rt = 255), take())
        now += 3 * MS
        // One tap on B that the PC has not heard of.
        set(PadState(PadButton.A or PadButton.B, rt = 255))
        set(PadState(PadButton.A, rt = 255, lx = 5))
        box.letGo()
        assertEquals("as soon as the pace allows", 5 * MS, box.wait(now))
        assertEquals(listOf(PadState()), sent(30))
        // Nor when it comes while a message is on its way that then does not leave.
        now += 100 * MS
        set(PadState(PadButton.X))
        take()
        box.letGo()
        box.notSent()
        assertEquals(setOf(PadState()), sent(100).toSet())
        // And pressed again it is there.
        set(PadState(PadButton.X))
        assertEquals(PadState(PadButton.X), sent(9).single())
    }

    @Test
    fun a_short_letting_go_arrives_as_well() {
        set(PadState(PadButton.X, lt = 255))
        sent(20)
        set(PadState())
        set(PadState(PadButton.X, lt = 255))
        assertEquals(listOf(PadState(), PadState(PadButton.X, lt = 255)), sent(30))
    }

    @Test
    fun only_the_newest_state_waits() {
        sent(1)
        for (x in 1..100) set(PadState(lx = x))
        assertEquals(listOf(PadState(lx = 100)), sent(20))
    }

    @Test
    fun a_slide_from_side_to_side_never_presses_both() {
        sent(1)
        set(PadState(PadButton.LEFT))
        set(PadState())
        set(PadState(PadButton.RIGHT))
        assertEquals(listOf(PadState(PadButton.LEFT), PadState(PadButton.RIGHT)), sent(30))
    }

    @Test
    fun what_did_not_leave_is_said_again_as_it_is_by_then() {
        sent(10)
        set(PadState(PadButton.A))
        take()
        box.notSent()
        now += 8 * MS
        set(PadState(PadButton.A, lx = 7))
        take()
        box.notSent()
        now += 8 * MS
        set(PadState(PadButton.B, lx = 9))
        // The tap on A is not lost, and nothing in between is kept.
        assertEquals(listOf(PadState(PadButton.A or PadButton.B, lx = 9), PadState(PadButton.B, lx = 9)), sent(30))
    }

    @Test
    fun a_tap_from_long_ago_is_not_said_any_more() {
        sent(10)
        set(PadState(PadButton.A))
        take()
        box.notSent()
        set(PadState())
        now += 300 * MS
        assertEquals(PadState(), take())
        // Nor is one from before the connection.
        set(PadState(PadButton.Y))
        set(PadState(lx = 3))
        box.begin(now)
        assertEquals(listOf(PadState(lx = 3)), sent(20))
    }

    /** The link takes nothing for 0.6 s, and a trigger moves all the time. */
    private fun afterAStall(taps: Map<Int, Int>): List<PadState> {
        sent(100)
        var button = 0
        for (ms in 0 until 600) {
            taps[ms]?.let { button = it }
            taps[ms - 5]?.let { button = 0 }
            set(PadState(button, lt = 250 - ms / 10))
            if (box.wait(now) <= 0) {
                take()
                box.notSent()
            }
            now += MS
        }
        return sent(200)
    }

    @Test
    fun an_old_tap_is_not_said_whatever_else_moves() {
        val said = afterAStall(mapOf(10 to PadButton.A))
        assertEquals(PadState(lt = 191), said.last())
        assertTrue("$said", said.none { it has PadButton.A })
    }

    @Test
    fun a_fresh_tap_beside_an_old_one_is_said() {
        val said = afterAStall(mapOf(10 to PadButton.A, 450 to PadButton.B))
        assertTrue("$said", said.none { it has PadButton.A })
        assertTrue("$said", said.any { it has PadButton.B })
        assertEquals(PadState(lt = 191), said.last())
    }
}

/** A PC that takes the controller, or refuses it. */
class FakePadPort(vararg answers: PadOpened) : PadPort {
    private val answers = ArrayDeque(answers.toList())
    /** What it says once [answers] are used up. */
    @Volatile var then: PadOpened = PadOpened.Ok(1)
    /** Of one message, and of all while it is set. */
    @Volatile var answer = 0L
    val opened = CopyOnWriteArrayList<Long>()
    val messages = CopyOnWriteArrayList<Pair<Long, PadState>>()
    val ended = CopyOnWriteArrayList<String>()
    val states get() = messages.map { it.second }

    override fun open(): PadOpened {
        opened += System.nanoTime()
        return synchronized(answers) { answers.removeFirstOrNull() } ?: then
    }

    override fun send(handle: Long, keys: Int, sticks: Long): Long {
        messages += System.nanoTime() to PadState(keys, sticks)
        return answer
    }

    override fun close(handle: Long) { ended += "close" }
    override fun cut(handle: Long) { ended += "cut" }
}

fun within(millis: Long, what: String, met: () -> Boolean) {
    val until = System.nanoTime() + millis * MS
    while (!met()) {
        assertTrue(what, System.nanoTime() < until)
        Thread.sleep(2)
    }
}

/** The thread that keeps the PC told. Its times are real ones. */
class PadSessionTest {
    private val asked = CopyOnWriteArrayList<Pair<Int, Int>>()
    private fun session(port: PadPort, vararg retries: Long = longArrayOf(20, 60)) =
        PadSession(port, { large, small -> asked += large to small }, hurry = {}, retries = retries)

    private fun PadSession.ends() {
        close()
        within(2_000, "the thread is still there") { finished }
    }

    @Test
    fun it_connects_tells_what_changes_and_says_goodbye() {
        val port = FakePadPort()
        val session = session(port)
        within(2_000, "connected") { session.ui.value == PadLink(connected = true) }
        session.set(PadState(PadButton.A).keys, 0)
        within(2_000, "A") { PadState(PadButton.A) in port.states }
        session.ends()
        assertEquals(PadState(PadButton.LEAVE), port.states.last())
        assertEquals(listOf("close"), port.ended)
        // Nothing more is heard of it.
        val count = port.messages.size
        session.set(PadState(PadButton.B).keys, 0)
        Thread.sleep(80)
        assertEquals(count, port.messages.size)
    }

    @Test
    fun never_more_than_125_a_second_and_every_50_ms_without_a_change() {
        val port = FakePadPort()
        val session = session(port)
        val until = System.nanoTime() + 600 * MS
        var x = 0
        while (System.nanoTime() < until) session.set(0, PadState(lx = x++ % 30_000).sticks)
        val busy = port.messages.map { it.first }
        assertTrue(busy.zipWithNext { a, b -> b - a }.all { it > 6 * MS })
        assertTrue("${busy.size}", busy.size in 20..77)
        Thread.sleep(500)
        assertTrue(port.messages.size - busy.size in 3..13)
        session.ends()
    }

    @Test
    fun the_rumble_and_the_lock_are_told() {
        val port = FakePadPort()
        port.answer = 200L or (90L shl 8) or (3L shl 16) or (1_500L shl 24)
        val session = session(port)
        within(2_000, "rumble") { (200 to 90) in asked }
        port.answer = 1L shl 49
        within(2_000, "locked") { session.ui.value == PadLink(connected = true, locked = true) }
        port.answer = 7L
        within(2_000, "unlocked") { session.ui.value == PadLink(connected = true) }
        session.ends()
        // Nothing shakes on.
        assertEquals(0 to 0, asked.last())
    }

    /** The goodbyes and the hanging up may take a while: the phone is still by then. */
    @Test
    fun the_shaking_ends_before_the_goodbyes_and_does_not_start_again() {
        val told = CopyOnWriteArrayList<String>()
        val port = object : PadPort {
            override fun open() = PadOpened.Ok(1)
            override fun send(handle: Long, keys: Int, sticks: Long): Long {
                if (keys ushr 16 == PadButton.LEAVE) told += "leave"
                return 200
            }
            override fun close(handle: Long) {
                Thread.sleep(300)
                told += "close"
            }
            override fun cut(handle: Long) = Unit
        }
        val session = PadSession(port, { large, _ -> told += if (large > 0) "shake" else "still" }, hurry = {})
        within(2_000, "shaking") { "shake" in told }
        session.ends()
        val from = told.indexOf("still")
        assertTrue("$told", from in 0 until told.indexOf("leave"))
        assertFalse("$told", "shake" in told.drop(from))
    }

    @Test
    fun a_link_that_takes_nothing_for_a_moment_still_hears_the_goodbye() {
        val taken = CopyOnWriteArrayList<Long>()
        fun port(blockedFor: Long) = object : PadPort {
            var first = 0L
            override fun open() = PadOpened.Ok(1)
            override fun send(handle: Long, keys: Int, sticks: Long): Long {
                if (keys ushr 16 != PadButton.LEAVE) return 0
                val now = System.nanoTime()
                if (first == 0L) first = now
                if (now - first < blockedFor * MS) return 1L shl 48
                taken += now
                return 0
            }
            override fun close(handle: Long) = Unit
            override fun cut(handle: Long) = Unit
        }
        val short = session(port(300))
        within(2_000, "connected") { short.ui.value.connected }
        short.ends()
        assertEquals(5, taken.size)
        // And for good: it does not wait for ever.
        taken.clear()
        val never = session(port(60_000))
        within(2_000, "connected") { never.ui.value.connected }
        val before = System.nanoTime()
        never.ends()
        assertTrue(System.nanoTime() - before < 900 * MS)
        assertEquals(0, taken.size)
    }

    /** A call, or something over the page: also what was only just pressed is let go at once. */
    @Test
    fun taken_away_by_android_nothing_is_held_for_a_while() {
        val port = FakePadPort()
        // Twenty times as slow: 20 ms are 400, and the 8 between two messages 160.
        val session = PadSession(port, { _, _ -> }, { System.nanoTime() / 20 }, {})
        val hands = PadHands(GamepadLayout.of(824f, 384f, ButtonSize.Medium), { 0 })
        try {
            within(4_000, "connected") { port.states.isNotEmpty() }
            hands.session = session
            hands.down(1, 690f, 246f, 0)
            within(4_000, "A") { PadState(PadButton.A) in port.states }
            hands.up(1, 3)
            Thread.sleep(200)
            assertEquals("held for its 20 ms", PadState(PadButton.A), port.states.last())
            hands.cancel()
            within(4_000, "let go") { port.states.last() == PadState() }
            val pressed = port.messages.first { it.second == PadState(PadButton.A) }.first
            val held = (port.messages.last().first - pressed) / MS
            assertTrue("$held", held < 380)
        } finally {
            session.close()
            within(20_000, "the thread is still there") { session.finished }
        }
    }

    @Test
    fun a_lost_link_is_tried_again_ever_later_and_what_is_held_is_told_again() {
        val port = FakePadPort(PadOpened.Lost, PadOpened.Lost, PadOpened.Lost)
        val session = session(port, 20, 60)
        session.set(PadState(PadButton.RB).keys, 0)
        within(2_000, "connected") { session.ui.value.connected }
        val waits = port.opened.zipWithNext { a, b -> (b - a) / MS }
        assertEquals(3, waits.size)
        assertTrue("$waits", waits[0] >= 19 && waits[1] >= 59 && waits[2] >= 59)
        within(2_000, "RB") { PadState(PadButton.RB) in port.states }
        port.messages.clear()
        port.answer = -1
        within(2_000, "cut") { "cut" in port.ended }
        port.answer = 0
        within(2_000, "back") { session.ui.value.connected && PadState(PadButton.RB) in port.states }
        session.ends()
        assertEquals(listOf(300L, 1_000L, 2_000L, 3_000L), PadSession.RETRIES.toList())
    }

    @Test
    fun a_link_that_takes_nothing_is_said_to_be_connecting_and_then_replaced() {
        val port = FakePadPort()
        val session = session(port)
        within(2_000, "connected") { session.ui.value.connected }
        port.answer = 1L shl 48 or 255
        within(1_500, "connecting") { !session.ui.value.connected }
        assertEquals(emptyList<String>(), port.ended.toList())
        assertEquals(0 to 0, asked.last())
        within(3_000, "replaced") { "cut" in port.ended }
        port.answer = 0
        within(2_000, "connected again") { session.ui.value.connected }
        session.ends()
    }

    @Test
    fun a_refusal_ends_it() {
        for (why in PadNo.entries) {
            val port = FakePadPort(PadOpened.No(why))
            val session = session(port)
            within(2_000, "ended") { session.finished }
            assertEquals(PadLink(refused = why), session.ui.value)
            assertEquals(1, port.opened.size)
            assertEquals(emptyList<PadState>(), port.states)
        }
    }

    /**
     * What becomes of connections that end by themselves, on a clock that only they move. Each is a
     * word: `ended 40`, by the PC after 40 ms; `stuck 40`, it takes nothing for so long; `lost`, there
     * was none. After the last of them the PC is content.
     */
    private fun after(vararg connections: String): Pair<PadLink, Int> {
        val now = AtomicLong()
        val opened = AtomicInteger()
        val port = object : PadPort {
            private val left = ArrayDeque(connections.toList())
            private var how = listOf<String>()
            override fun open(): PadOpened {
                opened.incrementAndGet()
                how = left.removeFirstOrNull().orEmpty().split(" ")
                return if (how[0] == "lost") PadOpened.Lost else PadOpened.Ok(1)
            }
            override fun send(handle: Long, keys: Int, sticks: Long): Long {
                if (how.size < 2) return 0
                now.addAndGet(how[1].toLong() * MS)
                return if (how[0] == "ended") -1 else 1L shl 48
            }
            override fun close(handle: Long) = Unit
            override fun cut(handle: Long) = Unit
        }
        val session = PadSession(port, { _, _ -> }, { now.get() }, {}, longArrayOf(0))
        try {
            within(2_000, "neither ended nor connected") {
                session.finished || opened.get() == connections.size + 1 && session.ui.value.connected
            }
            return session.ui.value to opened.get()
        } finally {
            session.ends()
        }
    }

    /** An error of the driver that nobody knows: the game would see a controller come and go for ever. */
    @Test
    fun three_short_connections_in_a_row_and_it_stops_trying() {
        val failed = PadLink(refused = PadNo.Failed)
        assertEquals(failed to 3, after("ended 0", "ended 40", "ended 5000", "ended 0"))
        // One that lasted begins the count again.
        assertEquals(failed to 6, after("ended 0", "ended 0", "ended 5001", "ended 0", "ended 0", "ended 0", "ended 0"))
        val connected = PadLink(connected = true)
        assertEquals(connected to 3, after("ended 0", "ended 0"))
    }

    @Test
    fun a_network_that_comes_and_goes_is_tried_for_ever() {
        val connected = PadLink(connected = true)
        assertEquals(connected to 7, after("stuck 2001", "stuck 2001", "stuck 2001", "stuck 2001", "stuck 2001", "stuck 2001"))
        assertEquals(connected to 7, after("lost", "lost", "lost", "lost", "lost", "lost"))
        assertEquals(connected to 6, after("ended 0", "ended 0", "lost", "ended 0", "ended 0"))
        assertEquals(connected to 6, after("ended 0", "ended 0", "stuck 2001", "ended 0", "ended 0"))
    }

    @Test
    fun while_the_pc_is_locked_the_phone_does_not_shake() {
        val port = FakePadPort()
        val locked = 1L shl 49
        port.answer = 200
        val session = session(port)
        within(2_000, "shaking") { (200 to 0) in asked }
        port.answer = 200L or locked
        within(2_000, "locked") { session.ui.value.locked }
        val from = asked.size
        within(2_000, "more answers") { asked.size > from + 3 }
        assertEquals(setOf(0 to 0), asked.drop(from).toSet())
        port.answer = 90
        within(2_000, "shaking again") { asked.last() == 90 to 0 }
        session.ends()
    }

    @Test
    fun closed_while_it_waits_to_try_again_it_is_gone_at_once() {
        val port = FakePadPort()
        port.then = PadOpened.Lost
        val session = session(port, 60_000)
        within(2_000, "tried") { port.opened.size == 1 }
        val before = System.nanoTime()
        session.ends()
        assertTrue(System.nanoTime() - before < 1_000 * MS)
    }

    @Test
    fun the_next_waits_until_the_one_before_has_said_goodbye() {
        val port = FakePadPort()
        val first = session(port)
        within(2_000, "connected") { first.ui.value.connected }
        first.close()
        val second = session(port)
        within(2_000, "connected") { second.ui.value.connected }
        assertTrue(first.finished || "close" in port.ended)
        val goodbye = port.states.indexOfLast { it.buttons == PadButton.LEAVE }
        within(2_000, "more") { port.states.size > goodbye + 1 }
        second.ends()
    }

    /** Left while the PC still starts the controller, and opened again at once. */
    @Test
    fun the_next_waits_also_for_one_that_is_still_connecting() {
        val port = FakePadPort()
        val started = java.util.concurrent.CountDownLatch(1)
        val slow = object : PadPort by port {
            override fun open(): PadOpened {
                started.await()
                return port.open()
            }
        }
        val first = session(slow)
        Thread.sleep(50)
        first.close()
        val second = session(port)
        // Opened and closed meanwhile: it does not wait to be gone.
        val third = session(port)
        third.close()
        within(1_000, "the third is gone") { third.finished }
        Thread.sleep(200)
        assertEquals(0, port.opened.size)
        started.countDown()
        within(2_000, "the first is gone") { first.finished }
        within(2_000, "connected") { second.ui.value.connected }
        within(2_000, "in") { port.states.lastOrNull() == PadState() }
        assertEquals(listOf("close"), port.ended)
        second.ends()
    }

    @Test
    fun once_the_pc_hangs_up_no_more_goodbyes_are_said() {
        val port = object : PadPort {
            val goodbyes = CopyOnWriteArrayList<Int>()
            override fun open() = PadOpened.Ok(1)
            override fun send(handle: Long, keys: Int, sticks: Long): Long {
                if (keys ushr 16 != PadButton.LEAVE) return 0
                goodbyes += keys
                return if (goodbyes.size == 2) -1 else 0
            }
            override fun close(handle: Long) = Unit
            override fun cut(handle: Long) = Unit
        }
        val session = session(port)
        within(2_000, "connected") { session.ui.value.connected }
        session.ends()
        assertEquals(2, port.goodbyes.size)
        assertFalse(session.ui.value.locked)
    }
}
