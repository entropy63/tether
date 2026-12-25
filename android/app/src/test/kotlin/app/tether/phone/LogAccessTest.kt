package app.tether.phone

import app.tether.phone.clip.CopyCheck
import app.tether.phone.clip.LogAccess
import app.tether.phone.clip.LogAnswer
import app.tether.phone.clip.LogCommand
import app.tether.phone.clip.LogMemory
import app.tether.phone.clip.LogState
import app.tether.phone.clip.hasLogGroup
import app.tether.phone.clip.isSystemClipboardLine
import app.tether.phone.ui.settings.verdict
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.util.concurrent.LinkedBlockingQueue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestCoroutineScheduler
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

private const val UID = 10321
private const val OWN = "12-25 10:00:01.000 10321:  900  901 I Tether  : own line"
private const val OTHERS = "12-25 10:00:01.000  1000:  600  610 D WifiService: scan"
private const val DENIAL =
    "12-25 10:00:02.000  1000:  600  640 E ClipboardService: Denying clipboard access to app.tether.phone, x"

/** Output a test writes to and ends when it likes. */
private class Pipe : InputStream() {
    private val chunks = LinkedBlockingQueue<ByteArray>()
    private var chunk = ByteArray(0)
    private var at = 0
    private var over = false

    fun say(line: String) = chunks.put("$line\n".toByteArray())
    fun end() = chunks.put(ByteArray(0))

    private fun fill(): Boolean {
        while (!over && at == chunk.size) {
            chunk = chunks.take()
            at = 0
            over = chunk.isEmpty()
        }
        return !over
    }

    override fun read(): Int = if (fill()) chunk[at++].toInt() and 0xff else -1

    override fun read(into: ByteArray, off: Int, len: Int): Int {
        if (!fill()) return -1
        val n = minOf(len, chunk.size - at)
        chunk.copyInto(into, off, at, at + n)
        at += n
        return n
    }
}

private class Logcat(
    val command: List<String>,
    private val name: String,
    private val events: MutableList<String>,
) : Process() {
    val out = Pipe()
    val err = Pipe()
    @Volatile var destroyed = false
    private var code = 0

    fun die(exit: Int, complaint: String) {
        code = exit
        err.say(complaint)
        err.end()
        out.end()
    }

    override fun getOutputStream() = ByteArrayOutputStream()
    override fun getInputStream() = out
    override fun getErrorStream() = err
    override fun waitFor() = code
    override fun exitValue() = code
    override fun destroy() {
        if (destroyed) return
        destroyed = true
        events += "end $name"
        out.end()
        err.end()
    }
}

private class Rig(var granted: Boolean = true, var front: Boolean = true, worked: Boolean = false) {
    private val scheduler = TestCoroutineScheduler()
    val scope = CoroutineScope(SupervisorJob() + StandardTestDispatcher(scheduler))
    val events = mutableListOf<String>()
    val readers = mutableListOf<Logcat>()
    val checks = mutableListOf<Logcat>()
    val lines = mutableListOf<String>()
    val memory = object : LogMemory {
        override var worked = worked
        override var command = LogCommand.Probe
    }
    val access = LogAccess(
        scope = scope,
        granted = { granted },
        inFront = { front },
        memory = memory,
        ownUid = UID,
        onLine = { lines += it },
        changed = {},
        clock = { scheduler.currentTime },
        time = { 1_000_000 + scheduler.currentTime },
        spawn = { command ->
            val dump = "-d" in command
            val list = if (dump) checks else readers
            val name = "${if (dump) "check" else "reader"} ${list.size + 1}"
            Logcat(command, name, events).also {
                list += it
                events += "start $name"
            }
        },
    )
    val state: LogState get() = access.state.value
    val now get() = scheduler.currentTime

    fun pass(ms: Long = 0) {
        scheduler.advanceTimeBy(ms)
        scheduler.runCurrent()
    }

    /** Wait for the threads that read the two logcats; the clock stands still meanwhile. */
    fun until(what: () -> Boolean) {
        repeat(600) {
            scheduler.runCurrent()
            if (what()) return
            Thread.sleep(5)
        }
        fail("did not happen: $state")
    }

    /** A look through the log that Android holds up until logcat gives up on it. */
    fun held() {
        pass(5_000)
        checks.last().out.end()
    }

    /** Android answers the question that is open. */
    fun answer(yes: Boolean) {
        val asked = checks.size
        pass(800)
        until { checks.size == asked + 1 || !state.checking }
        checks.last().out.say(if (yes) OTHERS else OWN)
        checks.last().out.end()
        until { !state.checking }
    }
}

class LogAccessTest {
    private val rigs = mutableListOf<Rig>()

    private fun rig(front: Boolean = true, worked: Boolean = false) =
        Rig(front = front, worked = worked).also { rigs += it }

    @After
    fun over() = rigs.forEach {
        it.access.stop()
        it.scope.cancel()
    }

    @Test
    fun allow_starts_the_test_apps_reader_at_once_with_no_uid_filter() {
        val rig = rig()
        rig.access.ask()
        assertEquals(
            listOf("logcat", "-T", "1", "-v", "uid", "ClipboardService:E", "*:S"),
            rig.readers.single().command,
        )
        assertTrue(rig.state.checking)
        assertTrue(rig.state.readerRunning)
        assertEquals(true, rig.state.askedInFront)
        assertFalse(rig.state.flowing)
    }

    @Test
    fun pressing_again_ends_the_old_reader_before_the_new_one_starts() {
        val rig = rig()
        rig.access.ask()
        rig.pass(800)
        rig.until { rig.checks.size == 1 }
        rig.access.ask()
        // No waiting: the second reader is there before any time has passed.
        assertEquals(2, rig.readers.size)
        assertTrue(rig.readers[0].destroyed)
        assertTrue(rig.checks[0].destroyed)
        assertFalse(rig.readers[1].destroyed)
        assertTrue(rig.events.indexOf("end reader 1") < rig.events.indexOf("start reader 2"))
        assertTrue(rig.state.checking)
    }

    @Test
    fun a_no_is_said_and_one_that_follows_at_once_is_told_apart() {
        val rig = rig()
        rig.access.ask()
        rig.answer(false)
        assertTrue(rig.state.refused)
        assertFalse(rig.state.tooSoon)
        assertFalse(rig.state.flowing)
        assertFalse(rig.state.readerRunning)
        assertTrue(rig.readers.single().destroyed)
        assertEquals(LogAnswer.Kind.NO, rig.state.answer!!.kind)
        assertFalse(rig.memory.worked)

        rig.access.ask()
        assertEquals(2, rig.readers.size)
        assertFalse("the last no is not left standing while asking", rig.state.refused)
        rig.answer(false)
        assertTrue(rig.state.tooSoon)

        rig.pass(61_000)
        rig.access.ask()
        rig.answer(false)
        assertFalse(rig.state.tooSoon)
    }

    @Test
    fun a_yes_is_followed_by_a_fresh_reader_and_remembered() {
        val rig = rig()
        rig.access.ask()
        rig.answer(true)
        assertTrue(rig.state.flowing)
        assertFalse(rig.state.refused)
        assertEquals(2, rig.readers.size)
        assertTrue(rig.readers[0].destroyed)
        assertTrue(rig.state.readerRunning)
        assertTrue(rig.memory.worked)
        assertEquals(LogAnswer.Kind.YES, rig.state.answer!!.kind)
        // Others' lines were seen, but no copy yet: nothing says copies work.
        assertNull(rig.state.lastLine)
    }

    @Test
    fun only_androids_own_clipboard_line_counts() {
        val rig = rig()
        rig.access.ask()
        val reader = rig.readers.single()
        reader.out.say("--------- beginning of main")
        reader.out.say(DENIAL.replace(" 1000:", "10555:"))
        reader.out.say(DENIAL.replace("ClipboardService", "SomethingElse"))
        reader.out.say(DENIAL.replace(" E ", " I "))
        reader.out.say(DENIAL)
        rig.until { rig.lines.isNotEmpty() }
        assertEquals(listOf(DENIAL), rig.lines)
        assertTrue(rig.state.flowing)
        assertEquals(1_000_000L, rig.state.lastLine)
    }

    @Test
    fun a_reader_that_dies_takes_the_claim_with_it_and_is_started_again_in_front() {
        val rig = rig()
        rig.access.ask()
        rig.answer(true)
        rig.readers.last().die(1, "logcat: Unexpected EOF!")
        rig.until { !rig.state.readerRunning }
        assertFalse(rig.state.flowing)
        assertEquals("code 1: logcat: Unexpected EOF!", rig.state.readerError)
        val before = rig.readers.size
        rig.pass(10_000)
        assertEquals(before + 1, rig.readers.size)
    }

    @Test
    fun a_reader_that_dies_in_the_background_is_left_alone() {
        val rig = rig()
        rig.access.ask()
        rig.answer(true)
        rig.front = false
        rig.readers.last().die(1, "gone")
        rig.until { !rig.state.readerRunning }
        val before = rig.readers.size
        rig.pass(60_000)
        assertEquals(before, rig.readers.size)
    }

    @Test
    fun opening_tether_asks_only_where_it_has_worked_before_and_never_from_behind() {
        val fresh = rig()
        fresh.access.auto()
        assertTrue(fresh.readers.isEmpty())

        val hidden = rig(front = false, worked = true)
        hidden.access.auto()
        assertTrue(hidden.readers.isEmpty())

        val again = rig(worked = true)
        again.access.auto()
        assertEquals(1, again.readers.size)
        again.answer(false)
        again.access.auto()
        assertEquals("not again within the minute", 1, again.readers.size)
        again.pass(65_000)
        again.access.auto()
        assertEquals(2, again.readers.size)
    }

    @Test
    fun a_question_still_open_is_waited_for_and_the_reader_kept() {
        val rig = rig()
        rig.access.ask()
        rig.pass(800)
        rig.until { rig.checks.size == 1 }
        // logcat gives a dump five seconds, so this one ends with nothing while the box is up.
        rig.held()
        rig.until { rig.checks.size == 2 }
        assertTrue(rig.state.checking)
        assertFalse(rig.state.refused)
        assertFalse("the reader that waits with the question stays", rig.readers.single().destroyed)

        rig.checks.last().out.say(OTHERS)
        rig.checks.last().out.end()
        rig.until { !rig.state.checking }
        assertTrue(rig.state.flowing)
    }

    @Test
    fun no_box_is_said_after_a_while_and_no_answer_in_the_end() {
        val rig = rig()
        rig.access.ask()
        rig.pass(800)
        rig.until { rig.checks.size == 1 }
        rig.held()
        rig.until { rig.checks.size == 2 }
        assertFalse(rig.state.quiet)
        rig.held()
        rig.until { rig.checks.size == 3 }
        assertTrue(rig.state.quiet)

        var round = 3
        while (rig.state.checking) {
            rig.held()
            round++
            rig.until { rig.checks.size == round || !rig.state.checking }
        }
        assertEquals(LogAnswer.Kind.NONE, rig.state.answer!!.kind)
        assertTrue(rig.state.refused)
        assertTrue(rig.state.readerRunning)
        assertFalse(rig.readers.single().destroyed)
    }

    @Test
    fun the_other_ways_are_tried_a_minute_apart_until_one_works() {
        val rig = rig()
        rig.access.ask()
        rig.answer(false)
        val asked = rig.now
        rig.access.tryOthers()
        rig.pass()
        assertEquals(LogCommand.Bare, rig.state.trial!!.command)
        assertEquals(61, rig.state.trial!!.waitSeconds)
        assertEquals(1, rig.readers.size)

        rig.pass(61_000)
        assertEquals(2, rig.readers.size)
        assertEquals(asked + 61_000, rig.now)
        assertEquals(LogCommand.Bare.args, rig.readers[1].command)
        rig.answer(false)
        rig.until { rig.state.trial?.command == LogCommand.Old }

        rig.pass(61_000)
        assertEquals(LogCommand.Old.args, rig.readers[2].command)
        rig.answer(true)
        rig.until { rig.state.trial == null }
        assertEquals("It worked the way 0.3.1 did.", rig.state.trialResult)
        assertEquals(LogCommand.Old, rig.memory.command)
    }

    @Test
    fun a_window_over_tether_while_asking_is_noted() {
        val rig = rig()
        rig.access.windowLost()
        assertNull(rig.state.windowSeen)
        rig.access.ask()
        rig.access.windowLost()
        assertEquals(true, rig.state.windowSeen)
    }

    @Test
    fun without_the_permission_nothing_starts() {
        val rig = rig()
        rig.granted = false
        rig.access.ask()
        rig.access.tryOthers()
        rig.pass(1_000)
        assertTrue(rig.readers.isEmpty())
    }

    @Test
    fun lines_and_groups_are_read_exactly() {
        assertTrue(isSystemClipboardLine(DENIAL, LogCommand.Probe))
        assertTrue(isSystemClipboardLine(DENIAL.replace(" 1000:", "system:"), LogCommand.Probe))
        assertFalse(isSystemClipboardLine(DENIAL.replace(" 1000:", "10000:"), LogCommand.Probe))
        val bare = "12-25 10:00:02.000   600   640 E ClipboardService: Denying clipboard access to a.b"
        assertTrue(isSystemClipboardLine(bare, LogCommand.Bare))
        assertFalse(isSystemClipboardLine(bare, LogCommand.Probe))
        assertTrue(hasLogGroup("Name:\ttether\nGroups:\t1007 3003 9997 20321 50321 \n"))
        assertFalse(hasLogGroup("Name:\ttether\nGroups:\t3003 9997 11007\n"))
        assertFalse(hasLogGroup("Name:\ttether\n"))
    }

    @Test
    fun copy_check_says_working_only_once_a_copy_has_gone_through() {
        val on = CopyCheck(permission = true, logGroup = true, overlay = true, log = LogState(flowing = true))
        assertTrue(verdict(on).startsWith("Log access is on"))
        val seen = on.copy(log = on.log.copy(lastLine = 1))
        assertFalse(verdict(seen).startsWith("Working"))
        // Something sent by hand proves nothing about copies made elsewhere.
        assertFalse(verdict(seen.copy(lastSent = 2)).startsWith("Working"))
        assertTrue(verdict(seen.copy(lastSent = 2, lastWindowSent = 2)).startsWith("Working"))
        assertTrue(verdict(on.copy(overlay = false)).startsWith("Not working"))
        assertTrue(verdict(on.copy(permission = false)).startsWith("Not working"))
        assertTrue(verdict(CopyCheck(permission = true, overlay = true)).startsWith("Not checked"))
    }
}
