package app.tether.phone

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.pinch
import app.tether.phone.input.InputEvent
import app.tether.phone.input.InputEvent.Button
import app.tether.phone.input.InputEvent.Click
import app.tether.phone.input.InputEvent.Key
import app.tether.phone.input.InputEvent.Move
import app.tether.phone.input.InputEvent.Scroll
import app.tether.phone.input.MouseButton
import app.tether.phone.input.PcKey
import app.tether.phone.input.Zoom
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.Blocked
import app.tether.phone.link.LinkCode
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcState
import app.tether.phone.link.PcStats
import app.tether.phone.link.Phase
import app.tether.phone.link.Usage
import app.tether.phone.ui.keys.KeysScreen
import app.tether.phone.ui.keys.KeysUi
import app.tether.phone.ui.keys.TouchFeel
import app.tether.phone.ui.stats.Gauge
import app.tether.phone.ui.stats.Part
import app.tether.phone.ui.stats.StatsTab
import app.tether.phone.ui.stats.DiskRow
import app.tether.phone.ui.stats.diskRows
import app.tether.phone.ui.stats.gauges
import app.tether.phone.ui.stats.speed
import app.tether.phone.ui.stats.uptime
import app.tether.phone.ui.theme.TetherTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import app.tether.phone.input.Latch
import app.tether.phone.input.PcModifier
import app.tether.phone.ui.keys.KeysActions
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** What a finger on "Keys" asks of the PC. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class KeysScreenTest {
    @get:Rule val compose = createComposeRule()

    private val sent = mutableListOf<InputEvent>()
    private var ui by mutableStateOf(KeysUi("My-PC", enabled = true))

    private fun show() {
        compose.setContent { TetherTheme(dark = true) { KeysScreen(ui, { sent += it }) } }
        compose.waitForIdle()
    }

    @Test
    fun dragging_the_pad_moves_and_tapping_it_clicks() {
        show()
        compose.onNodeWithTag("touchpad").performTouchInput {
            down(Offset(100f, 100f))
            repeat(5) { moveBy(Offset(20f, 0f)) }
            up()
        }
        compose.waitForIdle()
        assertTrue(sent.isNotEmpty())
        assertTrue(sent.all { it is Move && it.dx > 0 && it.dy == 0 })
        sent.clear()
        compose.onNodeWithTag("touchpad").performTouchInput {
            down(Offset(100f, 100f))
            up()
        }
        compose.mainClock.advanceTimeBy(500)
        compose.waitForIdle()
        assertEquals(listOf<InputEvent>(Click(MouseButton.Left)), sent)
    }

    @Test
    fun a_click_button_is_down_while_held_also_while_the_pad_moves() {
        show()
        compose.onNodeWithText("Left click").performTouchInput { down(center) }
        compose.waitForIdle()
        assertEquals(listOf<InputEvent>(Button(MouseButton.Left, true)), sent)
        compose.onNodeWithText("Left click").performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(Button(MouseButton.Left, false), sent.last())
        assertEquals(2, sent.size)
    }

    @Test
    fun leaving_while_a_button_is_held_lets_go() {
        show()
        compose.onNodeWithText("Right click").performTouchInput { down(center) }
        compose.waitForIdle()
        ui = ui.copy(enabled = false)
        compose.waitForIdle()
        assertEquals(Button(MouseButton.Right, false), sent.last())
    }

    @Test
    fun the_keys_and_the_scroll_arrows() {
        show()
        listOf("Esc", "Tab", "Enter", "Delete").forEach { compose.onNodeWithText(it).performClick() }
        compose.onNodeWithTag("scroll").performTouchInput {
            down(Offset(centerX, 40f))
            up()
            down(Offset(centerX, height - 40f))
            up()
        }
        compose.waitForIdle()
        assertEquals(
            listOf(
                Key(PcKey.Escape), Key(PcKey.Tab), Key(PcKey.Enter), Key(PcKey.Delete),
                Scroll(120), Scroll(-120),
            ),
            sent,
        )
    }

    @Test
    fun the_toggles_the_start_key_and_the_lift_of_a_finger() {
        val asked = mutableListOf<String>()
        ui = ui.copy(modifiers = true)
        compose.setContent {
            TetherTheme(dark = true) {
                KeysScreen(
                    ui, { sent += it },
                    actions = KeysActions({ asked += it.wire }, { asked += "start" }, { asked += "lifted" }),
                )
            }
        }
        listOf("Ctrl", "Win", "Alt", "Shift").forEach { compose.onNodeWithText(it).performClick() }
        compose.onNodeWithText("Start").performClick()
        compose.waitForIdle()
        assertEquals(listOf("ctrl", "win", "alt", "shift", "start"), asked)
        asked.clear()
        compose.onNodeWithTag("scroll").performTouchInput {
            down(Offset(centerX, 40f))
            up()
        }
        compose.waitForIdle()
        assertEquals(listOf<InputEvent>(Scroll(120)), sent)
        assertEquals("lifted", asked.last())
    }

    @Test
    fun once_and_locked_are_told_apart_by_words() {
        ui = ui.copy(modifiers = true, mods = mapOf(PcModifier.Ctrl to Latch.Once, PcModifier.Alt to Latch.Locked))
        show()
        fun state(tag: String, said: String) = compose.onNodeWithTag(tag)
            .assert(SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, said))
        state("toggle-ctrl", "On for the next key")
        state("toggle-alt", "Locked on")
        state("toggle-win", "Off")
        compose.onNodeWithText("once", useUnmergedTree = true).assertExists()
        compose.onNodeWithText("locked", useUnmergedTree = true).assertExists()
    }

    @Test
    fun an_older_pc_has_no_toggles_and_says_why() {
        show()
        compose.onNodeWithText("Ctrl").assertDoesNotExist()
        compose.onNodeWithText("Start").assertDoesNotExist()
        compose.onNodeWithText("Update Tether on the PC for Ctrl, Win, Alt and Shift.").assertExists()
        compose.onNodeWithText("Esc").assertExists()
    }

    @Test
    fun what_windows_refuses_is_said_plainly() {
        show()
        ui = ui.copy(blocked = Blocked.AdminWindow)
        compose.onNodeWithText("Windows doesn't allow this on administrator windows").assertExists()
        ui = ui.copy(blocked = Blocked.LockScreen)
        compose.onNodeWithText("Windows doesn't allow this on the lock screen").assertExists()
        ui = ui.copy(blocked = null, notice = "Did not reach the PC.")
        compose.onNodeWithText("Did not reach the PC.").assertExists()
    }

    @Test
    fun an_older_tether_on_the_pc_is_said_and_no_buttons_are_shown() {
        ui = KeysUi("My-PC", enabled = false, needsUpdate = true)
        show()
        compose.onNodeWithText("Update Tether on the PC to use this phone as its mouse and keyboard.").assertExists()
        compose.onNodeWithText("Left click").assertDoesNotExist()
        compose.onNodeWithText("Show keyboard").assertDoesNotExist()
    }

    @Test
    fun nothing_is_sent_while_the_pc_is_away() {
        ui = KeysUi("My-PC", enabled = false)
        show()
        compose.onNodeWithText("Left click").performClick()
        compose.onNodeWithText("Esc").performClick()
        compose.onNodeWithTag("touchpad").performTouchInput {
            down(center)
            up()
        }
        compose.mainClock.advanceTimeBy(500)
        compose.waitForIdle()
        assertTrue(sent.isEmpty())
    }

    @Test
    fun a_pinch_on_the_pad_zooms() {
        var total = 0
        val zoom = object : Zoom {
            override fun allowed() = true
            override fun by(notches: Int) { total += notches }
            override fun done() = Unit
        }
        compose.setContent {
            TetherTheme(dark = true) { KeysScreen(ui, { sent += it }, feel = TouchFeel(zoom = zoom)) }
        }
        compose.onNodeWithTag("touchpad").performTouchInput {
            pinch(center - Offset(40f, 0f), center - Offset(200f, 0f), center + Offset(40f, 0f), center + Offset(200f, 0f))
        }
        compose.waitForIdle()
        assertTrue("$total", total >= 3)
        assertTrue(sent.none { it is Scroll })
    }

    @Test
    fun three_fingers_tap_a_middle_click_only_on_a_pc_that_has_one() {
        var feel by mutableStateOf(TouchFeel())
        compose.setContent { TetherTheme(dark = true) { KeysScreen(ui, { sent += it }, feel = feel) } }
        fun tap() {
            compose.onNodeWithTag("touchpad").performTouchInput {
                for (id in 0..2) down(id, Offset(100f + id * 100f, 100f))
                for (id in 0..2) up(id)
            }
            compose.waitForIdle()
        }
        tap()
        assertTrue(sent.isEmpty())
        feel = TouchFeel(middle = true)
        compose.waitForIdle()
        tap()
        assertEquals(listOf<InputEvent>(Click(MouseButton.Middle)), sent)
    }
}

/** The Stats tab is live while shown, and leaves out what the PC cannot tell. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class StatsScreenTest {
    @get:Rule val compose = createComposeRule()

    private var reads = 0
    private var answer: Answer<PcStats> = Answer.Ok(PcStats(cpuPercent = 12))
    private var link by mutableStateOf(online())
    private var shown by mutableStateOf(true)

    private fun online(stats: Boolean = true) = LinkUi(Phase.Online, "My-PC", PcState(stats = stats))

    private fun show() {
        compose.setContent {
            TetherTheme(dark = true) {
                if (shown) {
                    StatsTab(link, {
                        reads++
                        answer
                    })
                }
            }
        }
        compose.waitForIdle()
    }

    private fun change(block: () -> Unit) {
        compose.runOnUiThread(block)
        compose.mainClock.advanceTimeBy(100)
        compose.waitForIdle()
    }

    private fun pass(millis: Long) {
        compose.mainClock.advanceTimeBy(millis)
        compose.waitForIdle()
    }

    @Test
    fun reads_about_once_a_second_and_only_while_shown() {
        show()
        val first = reads
        assertTrue(first >= 1)
        pass(6_000)
        assertTrue("about one a second: ${reads - first}", reads - first in 6..11)
        compose.onNodeWithText("Live").assertExists()
        change { shown = false }
        val left = reads
        pass(10_000)
        assertEquals(left, reads)
    }

    @Test
    fun numbers_that_stay_after_the_pc_is_gone_are_marked_old() {
        show()
        change { link = LinkUi(Phase.Off, "My-PC") }
        val gone = reads
        pass(10_000)
        assertEquals(gone, reads)
        compose.onNodeWithText("12%").assertExists()
        compose.onNodeWithText("Old, from", substring = true).assertExists()
        compose.onNodeWithText("Live").assertDoesNotExist()
        change { link = online() }
        assertTrue(reads > gone)
        compose.onNodeWithText("Live").assertExists()
    }

    @Test
    fun a_pc_that_comes_later_is_read_then() {
        link = LinkUi(Phase.Connecting, "My-PC")
        show()
        assertEquals(0, reads)
        change { link = online() }
        assertEquals(1, reads)
    }

    @Test
    fun a_reading_that_failed_is_said_and_tried_again() {
        answer = Answer.Error(LinkCode.Failed)
        show()
        compose.onNodeWithText("Could not read the PC.").assertExists()
        val first = reads
        answer = Answer.Ok(PcStats(cpuPercent = 7))
        pass(3_000)
        assertTrue(reads > first)
        compose.onNodeWithText("7%").assertExists()
        compose.onNodeWithText("Could not read the PC.").assertDoesNotExist()
    }

    @Test
    fun every_card_and_drive_is_shown_and_nothing_unknown_reads_as_zero() {
        val gb = 1L shl 30
        for ((cards, drives) in listOf(0 to 1, 1 to 1, 2 to 3)) {
            val json = """{"ok":{"cpu_percent":5,"gpus":[${
                (1..cards).joinToString(",") { """{"name":"Card $it","percent":null,"celsius":null,"memory":null}""" }
            }],"disks":[${
                (1..drives).joinToString(",") { """{"name":"D$it:","space":{"used":$gb,"total":${2 * gb}}}""" }
            }]}}"""
            val read = (Answers.stats(json) as Answer.Ok).value
            assertEquals(cards, read.gpus.size)
            assertEquals(drives, diskRows(read).size)
            val shown = gauges(read)
            assertEquals(cards, shown.count { it.title.startsWith("Graphics") })
            assertTrue(shown.filter { it.title.startsWith("Graphics") }.all { it.percent == null })
            assertTrue(shown.none { it.title.startsWith("Disk") })
            assertEquals("Temperature not available", shown.first { it.title == "Processor" }.detail)
            assertEquals(DiskRow("D1:", "1 of 2 GB used", 50, "Activity not available"), diskRows(read).first())
        }
    }

    @Test
    fun an_older_tether_on_the_pc_is_said_and_never_asked() {
        link = online(stats = false)
        show()
        compose.onNodeWithText("Update Tether on the PC to see its stats here.").assertExists()
        pass(5_000)
        assertEquals(0, reads)
    }

    @Test
    fun the_reading_is_parsed_and_what_is_missing_is_left_out() {
        val full = Answers.stats(
            """{"ok":{"cpu_percent":12,"cpu_mhz":3800,"cpu_celsius":54,
            "memory":{"used":12240656793,"total":34359738368},"gpu_name":"RTX","gpu_percent":41,
            "gpu_celsius":58,"disk":{"used":327491256320,"total":536870912000},"disk_name":"C:",
            "net_down":2200000,"net_up":300000,"uptime_secs":18720}}""",
        ) as Answer.Ok
        assertEquals(
            listOf(
                Gauge(Part.Processor, "Processor", 12, "3.8 GHz · 54 °C"),
                Gauge(Part.Graphics, "Graphics", 41, "58 °C"),
                Gauge(Part.Memory, "Memory", 36, "11.4 of 32 GB used"),
            ),
            gauges(full.value),
        )
        assertEquals(listOf(DiskRow("C:", "305 of 500 GB used", 61, null)), diskRows(full.value))
        assertEquals("2.1 MB/s", speed(full.value.netDown!!))
        assertEquals("0.3 MB/s", speed(full.value.netUp!!))
        assertEquals("12 KB/s", speed(12_000))
        assertEquals("5 h 12 min", uptime(full.value.uptimeSecs!!))
        assertEquals("2 d 3 h", uptime(183_600))

        val little = Answers.stats(
            """{"ok":{"cpu_percent":null,"cpu_mhz":null,"cpu_celsius":null,
            "memory":{"used":1073741824,"total":8589934592},"gpu_name":null,"gpu_percent":null}}""",
        ) as Answer.Ok
        assertEquals(PcStats(memory = Usage(1_073_741_824, 8_589_934_592)), little.value)
        assertEquals(listOf(Gauge(Part.Memory, "Memory", 13, "1 of 8 GB used")), gauges(little.value))
        assertEquals(emptyList<Gauge>(), gauges(PcStats()))
        assertEquals(
            listOf(Gauge(Part.Processor, "Processor", null, "54 °C")),
            gauges(PcStats(cpuCelsius = 54)),
        )
    }

    @Test
    fun nothing_is_shown_as_zero_when_the_pc_cannot_tell() {
        answer = Answer.Ok(PcStats(uptimeSecs = 600))
        show()
        compose.onNodeWithText("Uptime 10 min").assertExists()
        listOf("Processor", "Memory", "Graphics", "Network", "0%").forEach {
            compose.onNodeWithText(it).assertDoesNotExist()
        }
    }
}
