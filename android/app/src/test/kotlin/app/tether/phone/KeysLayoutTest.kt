package app.tether.phone

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.DpRect
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.tether.phone.input.InputEvent
import app.tether.phone.input.MouseButton
import app.tether.phone.input.PadSettings
import app.tether.phone.link.Blocked
import app.tether.phone.ui.keys.KeysScreen
import app.tether.phone.ui.keys.KeysUi
import app.tether.phone.ui.keys.PadLayout
import app.tether.phone.ui.keys.PadRow
import app.tether.phone.ui.keys.PadRow.Clicks
import app.tether.phone.ui.keys.PadRow.Keyboard
import app.tether.phone.ui.keys.PadRow.Keys
import app.tether.phone.ui.keys.PadRow.Modifiers
import app.tether.phone.ui.keys.PadRow.Pad
import app.tether.phone.ui.keys.Strip
import app.tether.phone.ui.theme.TetherTheme
import kotlin.math.abs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class KeysLayoutTest {
    @get:Rule val compose = createComposeRule()

    /** Beside the PC's name, and it stays where there is little room for the name. */
    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    fun the_shield_is_beside_the_name_and_stays_on_a_narrow_phone() {
        var ui by mutableStateOf(KeysUi("My-PC", enabled = true, modifiers = true, adminWindows = true))
        compose.setContent { TetherTheme(dark = true) { KeysScreen(ui, {}) } }
        val shield = compose.onNodeWithContentDescription("Administrator windows can be controlled")
        val name = compose.onNodeWithText("My-PC").getBoundsInRoot()
        val at = shield.assertIsDisplayed().getBoundsInRoot()
        assertTrue(at.left >= name.right && at.left - name.right < 12.dp)
        ui = ui.copy(pcName = "The computer in the workshop upstairs", screen = true)
        shield.assertIsDisplayed()
        assertTrue(shield.getBoundsInRoot().right - shield.getBoundsInRoot().left >= 14.dp)
        ui = ui.copy(adminWindows = false)
        shield.assertDoesNotExist()
    }

    private fun show(layout: PadLayout, ui: KeysUi = KeysUi("My-PC", enabled = true, modifiers = true)) {
        compose.setContent {
            TetherTheme(dark = true) { KeysScreen(ui, {}, settings = PadSettings(layout)) }
        }
        compose.waitForIdle()
    }

    private fun text(label: String): DpRect = compose.onNodeWithText(label).getUnclippedBoundsInRoot()
    private fun tag(name: String): DpRect = compose.onNodeWithTag(name).getUnclippedBoundsInRoot()

    @Test
    fun the_rows_stand_in_the_saved_order() {
        show(PadLayout(listOf(Keyboard, Keys, Pad, Modifiers, Clicks)))
        val tops = listOf(text("Show keyboard"), text("Esc"), tag("touchpad"), text("Ctrl"), text("Left click"))
        assertEquals(tops.map { it.top }.sorted(), tops.map { it.top })
    }

    @Test
    fun a_hidden_row_is_not_there_and_the_area_has_its_saved_height() {
        show(PadLayout(hidden = setOf(Keys, Modifiers), padHeight = 480))
        compose.onNodeWithText("Esc").assertDoesNotExist()
        compose.onNodeWithText("Ctrl").assertDoesNotExist()
        val pad = tag("touchpad")
        assertEquals(480f, (pad.bottom - pad.top).value, 1f)
    }

    @Test
    fun the_strip_is_on_the_side_that_was_chosen() {
        show(PadLayout(strip = Strip.Left))
        assertEquals(tag("touchpad").left, tag("scroll").left)
    }

    @Test
    fun the_strip_is_on_that_side_also_from_right_to_left() {
        var strip by mutableStateOf(Strip.Left)
        compose.setContent {
            CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) {
                TetherTheme(dark = true) {
                    KeysScreen(
                        KeysUi("My-PC", enabled = true, blocked = Blocked.AdminWindow), {},
                        settings = PadSettings(PadLayout(strip = strip)),
                    )
                }
            }
        }
        compose.waitForIdle()
        assertEquals(tag("touchpad").left, tag("scroll").left)
        assertTrue("the message is clear of it", tag("banner").left >= tag("scroll").right)
        assertTrue((tag("touchpad").right - tag("banner").right).value < 40)
        strip = Strip.Right
        compose.waitForIdle()
        assertEquals(tag("touchpad").right, tag("scroll").right)
        assertTrue("the message is clear of it", tag("banner").right <= tag("scroll").left)
    }

    @Test
    fun without_the_strip_a_message_has_the_whole_width() {
        show(PadLayout(strip = Strip.Off), KeysUi("My-PC", enabled = true, blocked = Blocked.AdminWindow))
        compose.onNodeWithTag("scroll").assertDoesNotExist()
        // With a strip it ends more than 48 dp before the edge.
        assertTrue((tag("touchpad").right - tag("banner").right).value < 40)
    }

    @Test
    fun a_message_lies_over_the_area_wherever_that_is() {
        show(
            PadLayout(listOf(Keyboard, Clicks, Modifiers, Keys, Pad), strip = Strip.Left),
            KeysUi("My-PC", enabled = true, modifiers = true, blocked = Blocked.LockScreen),
        )
        val (pad, banner) = tag("touchpad") to tag("banner")
        assertTrue(banner.top > pad.top && banner.bottom < pad.bottom)
        assertTrue("clear of the strip", banner.left >= tag("scroll").right)
    }

    @Test
    @Config(qualifiers = "w823dp-h384dp-land-xhdpi")
    fun lying_down_the_rows_stand_beside_the_area_in_the_saved_order() {
        show(PadLayout(listOf(Clicks, Pad, Keyboard, Modifiers, Keys), setOf(Modifiers)))
        val rows = listOf(text("Left click"), text("Show keyboard"), text("Esc"))
        assertEquals(rows.map { it.top }.sorted(), rows.map { it.top })
        assertTrue(rows.all { it.left > tag("touchpad").right })
        compose.onNodeWithText("Ctrl").assertDoesNotExist()
    }

    @Test
    @Config(qualifiers = "w412dp-h480dp-xhdpi")
    fun with_a_picture_the_hidden_rows_leave_it_their_room() {
        // Nothing of the picture is tested here, only what it may take.
        val seen = mutableListOf<Float>()
        compose.setContent {
            TetherTheme(dark = true) {
                KeysScreen(
                    KeysUi("My-PC", enabled = true, modifiers = true, screen = true), {},
                    settings = PadSettings(PadLayout(hidden = setOf(Clicks, Modifiers, Keys))),
                    preview = {
                        BoxWithConstraints { seen += maxHeight.value }
                    },
                )
            }
        }
        compose.waitForIdle()
        assertTrue("${seen.last()}", seen.last() > 180.dp.value)
    }

    @Test
    fun a_drag_holds_while_rows_move_and_the_window_shrinks() = dragging()

    @Test
    @Config(qualifiers = "w700dp-h915dp-xhdpi")
    fun a_drag_holds_when_the_rows_go_beside_the_area() = dragging()

    private fun dragging() {
        val sent = mutableListOf<InputEvent>()
        var layout by mutableStateOf(PadLayout())
        var height by mutableStateOf(900.dp)
        compose.setContent {
            TetherTheme(dark = true) {
                Box(Modifier.height(height)) {
                    KeysScreen(
                        KeysUi("My-PC", enabled = true, modifiers = true), { sent += it },
                        settings = PadSettings(layout),
                    )
                }
            }
        }
        compose.onNodeWithTag("touchpad").performTouchInput {
            down(Offset(60f, 60f))
            up()
            down(Offset(60f, 60f))
            repeat(5) { moveBy(Offset(20f, 0f)) }
        }
        compose.waitForIdle()
        assertTrue("$sent", InputEvent.Button(MouseButton.Left, true) in sent)
        listOf<() -> Unit>(
            { layout = PadLayout(listOf(Keys, Clicks, Pad, Keyboard, Modifiers), strip = Strip.Left) },
            { layout = layout.copy(hidden = setOf(Keys), padHeight = 200) },
            // Too short for the click buttons, then for all but the keyboard.
            { height = 300.dp },
            { height = 200.dp },
            { height = 900.dp },
            { layout = PadLayout() },
        ).forEach { change ->
            sent.clear()
            change()
            compose.waitForIdle()
            assertEquals(emptyList<InputEvent>(), sent)
            // What the area itself went is not the finger's way.
            compose.onNodeWithTag("touchpad").performTouchInput { moveBy(Offset(1f, 1f)) }
            compose.waitForIdle()
            assertSmall(sent)
        }
        compose.onNodeWithTag("touchpad").performTouchInput { up() }
        compose.waitForIdle()
        assertTrue("$sent", InputEvent.Button(MouseButton.Left, false) in sent)
    }

    @Test
    fun a_drag_begun_after_the_pc_came_does_not_jump_when_a_row_above_goes() {
        val sent = mutableListOf<InputEvent>()
        var ui by mutableStateOf(KeysUi("My-PC", enabled = false, modifiers = true))
        var layout by mutableStateOf(PadLayout(listOf(Clicks, Pad, Modifiers, Keys, Keyboard)))
        compose.setContent {
            TetherTheme(dark = true) { KeysScreen(ui, { sent += it }, settings = PadSettings(layout)) }
        }
        compose.waitForIdle()
        ui = ui.copy(enabled = true)
        compose.waitForIdle()
        compose.onNodeWithTag("touchpad").performTouchInput {
            down(Offset(60f, 60f))
            repeat(5) { moveBy(Offset(20f, 0f)) }
        }
        compose.waitForIdle()
        assertTrue("$sent", sent.isNotEmpty() && sent.all { it is InputEvent.Move && it.dy == 0 })
        val top = tag("touchpad").top
        sent.clear()
        layout = layout.copy(hidden = setOf(Clicks))
        compose.waitForIdle()
        assertTrue("the area went up", tag("touchpad").top < top)
        compose.onNodeWithTag("touchpad").performTouchInput { moveBy(Offset(1f, 1f)) }
        compose.waitForIdle()
        assertSmall(sent)
    }

    @Test
    @Config(qualifiers = "w412dp-h330dp-xhdpi")
    fun a_long_message_is_not_cut_off_by_a_short_area() {
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, 2f)) {
                TetherTheme(dark = true) {
                    KeysScreen(KeysUi("My-PC", enabled = true, modifiers = true, blocked = Blocked.AdminWindow), {})
                }
            }
        }
        compose.waitForIdle()
        val (pad, banner) = tag("touchpad") to tag("banner")
        assertTrue("$banner in $pad", banner.bottom > pad.bottom)
        compose.onNodeWithTag("banner").assertIsDisplayed()
        val seen = compose.onNodeWithTag("banner").getBoundsInRoot()
        assertEquals((banner.bottom - banner.top).value, (seen.bottom - seen.top).value, 0.5f)
    }

    @Test
    @Config(qualifiers = "w823dp-h384dp-land-xhdpi")
    fun lying_down_the_area_alone_has_the_whole_width() {
        show(PadLayout(hidden = setOf(Clicks, Modifiers, Keys, Keyboard)))
        val pad = tag("touchpad")
        assertEquals(823f - 28, (pad.right - pad.left).value, 1f)
        assertTrue((pad.bottom - pad.top).value > 250)
    }

    /** What a pixel of the finger's can have made, whichever way it went. */
    private fun assertSmall(sent: List<InputEvent>) = assertTrue(
        "$sent",
        sent.all {
            when (it) {
                is InputEvent.Move -> abs(it.dx) <= 4 && abs(it.dy) <= 4
                is InputEvent.Scroll -> abs(it.dy) <= 4
                else -> false
            }
        },
    )

    /** With the click buttons above the area, which go when the window gets short. */
    private fun scrolling(on: String, fingers: List<Offset>) {
        val sent = mutableListOf<InputEvent>()
        var height by mutableStateOf(900.dp)
        compose.setContent {
            TetherTheme(dark = true) {
                Box(Modifier.height(height)) {
                    KeysScreen(
                        KeysUi("My-PC", enabled = true, modifiers = true), { sent += it },
                        settings = PadSettings(PadLayout(listOf(Clicks, Pad, Modifiers, Keys, Keyboard))),
                    )
                }
            }
        }
        fun moveAll(dy: Float) {
            compose.onNodeWithTag(on).performTouchInput {
                fingers.indices.forEach { updatePointerBy(it, Offset(0f, dy)) }
                move()
            }
            compose.waitForIdle()
        }
        compose.onNodeWithTag(on).performTouchInput { fingers.forEachIndexed { i, at -> down(i, at) } }
        repeat(5) { moveAll(10f) }
        assertTrue("$sent", sent.isNotEmpty() && sent.all { it is InputEvent.Scroll })
        val top = tag("touchpad").top
        for (next in listOf(340.dp, 900.dp)) {
            sent.clear()
            height = next
            compose.waitForIdle()
            if (next < 900.dp) assertTrue("the area went up", tag("touchpad").top < top)
            moveAll(1f)
            assertSmall(sent)
        }
        sent.clear()
        moveAll(10f)
        assertTrue("$sent", sent.isNotEmpty() && sent.all { it is InputEvent.Scroll })
    }

    @Test
    fun the_strip_scrolls_as_far_as_the_finger_when_the_area_moves() = scrolling("scroll", listOf(Offset(30f, 150f)))

    @Test
    fun two_fingers_scroll_as_far_as_they_go_when_the_area_moves() =
        scrolling("touchpad", listOf(Offset(100f, 150f), Offset(300f, 150f)))

    @Test
    fun a_held_click_button_is_let_go_when_its_row_goes() {
        val sent = mutableListOf<InputEvent>()
        var layout by mutableStateOf(PadLayout())
        compose.setContent {
            TetherTheme(dark = true) {
                KeysScreen(KeysUi("My-PC", enabled = true), { sent += it }, settings = PadSettings(layout))
            }
        }
        compose.onNodeWithText("Left click").performTouchInput { down(center) }
        compose.waitForIdle()
        assertEquals(listOf<InputEvent>(InputEvent.Button(MouseButton.Left, true)), sent)
        layout = PadLayout(hidden = setOf(Clicks))
        compose.waitForIdle()
        assertEquals(InputEvent.Button(MouseButton.Left, false), sent.last())
        assertEquals(2, sent.size)
    }

    // Room for the densest of them; the window that is tested is set inside.
    @Test
    @Config(qualifiers = "w2300dp-h2700dp-mdpi")
    fun a_picture_that_takes_all_it_may_costs_no_row() {
        val labels = mapOf(Clicks to "Left click", Modifiers to "Ctrl", Keys to "Esc", Keyboard to "Show keyboard")
        var density by mutableStateOf(Density(1f))
        var window by mutableStateOf(DpSize.Zero)
        var hidden by mutableStateOf(emptySet<PadRow>())
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides density) {
                TetherTheme(dark = true) {
                    Box(Modifier.requiredSize(window)) {
                        KeysScreen(
                            KeysUi("My-PC", enabled = true, modifiers = true, screen = true), {},
                            settings = PadSettings(PadLayout(hidden = hidden)),
                            preview = { Box(Modifier.fillMaxSize()) },
                        )
                    }
                }
            }
        }
        val wrong = mutableListOf<String>()
        for (scale in listOf(2.625f, 2.75f, 2.8125f, 3.375f, 3.75f)) {
            for (size in listOf(DpSize(384.dp, 640.dp), DpSize(384.dp, 700.dp), DpSize(600.dp, 691.dp))) {
                for (set in 0 until 16) {
                    density = Density(scale)
                    window = size
                    hidden = labels.keys.filterIndexedTo(mutableSetOf()) { i, _ -> set and (1 shl i) != 0 }
                    compose.waitForIdle()
                    val pad = compose.onNodeWithTag("touchpad").fetchSemanticsNode().size
                    // Beside it are no rows.
                    var fine = pad.width == with(density) { size.width.roundToPx() - 2 * 14.dp.roundToPx() }
                    for ((row, label) in labels - hidden) {
                        val node = compose.onAllNodesWithText(label).fetchSemanticsNodes().firstOrNull()
                        fine = fine && node?.size?.height == with(density) { row.height.dp.roundToPx() }
                    }
                    if (!fine) wrong += "$scale $size without $hidden"
                }
            }
        }
        assertEquals("", wrong.joinToString("\n"))
    }
}
