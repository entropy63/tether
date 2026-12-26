package app.tether.phone

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.DpRect
import androidx.compose.ui.unit.dp
import app.tether.phone.input.InputEvent
import app.tether.phone.input.MouseButton
import app.tether.phone.input.PadSettings
import app.tether.phone.link.Blocked
import app.tether.phone.ui.keys.KeysScreen
import app.tether.phone.ui.keys.KeysUi
import app.tether.phone.ui.keys.PadLayout
import app.tether.phone.ui.keys.PadRow.Clicks
import app.tether.phone.ui.keys.PadRow.Keyboard
import app.tether.phone.ui.keys.PadRow.Keys
import app.tether.phone.ui.keys.PadRow.Modifiers
import app.tether.phone.ui.keys.PadRow.Pad
import app.tether.phone.ui.keys.Strip
import app.tether.phone.ui.theme.TetherTheme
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
                        androidx.compose.foundation.layout.BoxWithConstraints { seen += maxHeight.value }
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
        }
        compose.onNodeWithTag("touchpad").performTouchInput { up() }
        compose.waitForIdle()
        assertTrue("$sent", InputEvent.Button(MouseButton.Left, false) in sent)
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
}
