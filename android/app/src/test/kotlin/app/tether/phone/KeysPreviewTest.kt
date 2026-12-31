package app.tether.phone

import android.graphics.Bitmap
import android.graphics.Color
import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.DpRect
import app.tether.phone.input.PadSettings
import app.tether.phone.screen.PcScreen
import app.tether.phone.screen.Quality
import app.tether.phone.screen.ScreenInfo
import app.tether.phone.screen.ScreenPhase
import app.tether.phone.screen.ScreenUi
import app.tether.phone.ui.keys.KeysScreen
import app.tether.phone.ui.keys.KeysUi
import app.tether.phone.ui.keys.PadLayout
import app.tether.phone.ui.keys.PadRow
import app.tether.phone.ui.screen.PaneUi
import app.tether.phone.ui.screen.ScreenPane
import app.tether.phone.ui.theme.TetherTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The small picture on its page: from one edge of the phone to the other. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w384dp-h824dp-xhdpi")
class KeysPreviewTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private var phase by mutableStateOf(ScreenPhase.Showing)
    private var waiting by mutableStateOf(false)
    private var size by mutableStateOf(1280 to 720)
    /** What the PC has told of its screen before there is a picture. */
    private var told by mutableStateOf(0 to 0)
    private var layout by mutableStateOf(PadLayout())
    private var started = 0

    private fun show(pointer: Pair<Float, Float>? = null) {
        compose.setContent {
            TetherTheme(dark = true) {
                Phone {
                    KeysScreen(
                        KeysUi("My-PC", enabled = true, modifiers = true, screen = true), {},
                        settings = PadSettings(layout),
                        preview = { inline ->
                            val screens = listOf(PcScreen(0, "Main screen", true, width = told.first, height = told.second))
                            val info = ScreenInfo(screens, 0, size.first, size.second)
                            val ui = ScreenUi(phase, info.takeIf { phase == ScreenPhase.Showing && !waiting }, pointer)
                            if (inline) ScreenPane(PaneUi(ui, Quality.WIFI, waiting, screens = screens, shown = screens[0]), { _, _ -> }, { started++ }, {})
                        },
                    )
                }
            }
        }
        compose.waitForIdle()
    }

    private fun tag(tag: String) = compose.onNodeWithTag(tag).getUnclippedBoundsInRoot()
    private fun text(text: String) = compose.onNodeWithText(text).getUnclippedBoundsInRoot()
    private fun full() = compose.onNodeWithContentDescription("Full screen").getUnclippedBoundsInRoot()
    private val DpRect.wide get() = (right - left).value
    private val DpRect.high get() = (bottom - top).value

    private fun edgeToEdge(of: DpRect, phone: Float) {
        assertEquals(0f, of.left.value, 0f)
        assertEquals(phone, of.right.value, 0.01f)
    }

    /** No row went, and none is under the bar. */
    private fun allRows() {
        for (label in listOf("Left click", "Ctrl", "Esc", "Show keyboard")) compose.onNodeWithText(label).assertExists()
        assertTrue(text("Show keyboard").bottom <= tag("bottom bar").top)
    }

    @Test
    fun the_picture_runs_from_edge_to_edge() {
        show()
        edgeToEdge(tag("preview"), 384f)
        assertEquals(216f, tag("preview").high, 0.5f)
        allRows()
    }

    @Test
    fun everything_else_keeps_its_distance_from_the_edges() {
        show()
        assertEquals(14f, tag("touchpad").left.value, 0.5f)
        assertEquals(370f, tag("touchpad").right.value, 0.5f)
        val settings = compose.onNodeWithContentDescription("Preview settings").getUnclippedBoundsInRoot()
        assertEquals(14f, settings.left.value, 0.5f)
        assertEquals(370f, full().right.value, 0.5f)
        assertEquals(18f, tag("title").left.value, 0.5f)
        val switch = compose.onNodeWithContentDescription("Touchpad settings").getUnclippedBoundsInRoot()
        // It takes a finger 4 dp around what is drawn, which ends at 366.
        assertEquals(370f, switch.right.value, 0.5f)
    }

    @Test
    fun rows_that_are_hidden_leave_their_room_to_the_touch_area() {
        show()
        val before = tag("touchpad").high
        layout = PadLayout(hidden = setOf(PadRow.Clicks))
        compose.waitForIdle()
        edgeToEdge(tag("preview"), 384f)
        assertEquals(216f, tag("preview").high, 0.5f)
        compose.onNodeWithText("Left click").assertDoesNotExist()
        // The row and the gap under it.
        assertEquals(before + 56 + 10, tag("touchpad").high, 0.5f)
        layout = PadLayout(hidden = setOf(PadRow.Clicks, PadRow.Keys))
        compose.waitForIdle()
        assertEquals(before + 56 + 10 + 46 + 8, tag("touchpad").high, 0.5f)
        edgeToEdge(tag("preview"), 384f)
    }

    @Test
    fun with_the_rows_moved_the_picture_stays_on_top_at_its_full_width() {
        show()
        val before = tag("touchpad").high
        layout = PadLayout(PadRow.entries.reversed(), hidden = setOf(PadRow.Modifiers))
        compose.waitForIdle()
        edgeToEdge(tag("preview"), 384f)
        assertEquals(216f, tag("preview").high, 0.5f)
        val keyboard = text("Show keyboard")
        assertTrue(tag("preview").bottom <= keyboard.top && keyboard.bottom <= text("Esc").top)
        assertTrue(text("Esc").bottom <= text("Left click").top && text("Left click").bottom <= tag("touchpad").top)
        assertTrue(tag("touchpad").bottom <= tag("bottom bar").top)
        // The row and the 8 dp it had to the keys.
        assertEquals(before + 50 + 8, tag("touchpad").high, 0.5f)
    }

    /** With this much for the page the touch area kept 96 dp, and the picture was narrower. */
    @Test
    @Config(qualifiers = "w360dp-h735dp-xhdpi")
    fun the_touch_area_gives_way_before_the_picture() {
        show()
        edgeToEdge(tag("preview"), 360f)
        assertEquals(202.5f, tag("preview").high, 0.5f)
        assertTrue("${tag("touchpad").high}", tag("touchpad").high in 56f..95f)
        allRows()
    }

    @Test
    @Config(qualifiers = "w360dp-h660dp-xhdpi")
    fun at_its_smallest_the_area_stays_and_the_picture_gets_narrower_in_its_band() {
        show()
        assertEquals(56f, tag("touchpad").high, 1f)
        allRows()
        middle(360f)
    }

    /** The picture is narrower than the phone, in the middle of a band that is not. */
    private fun middle(phone: Float) {
        val (picture, band) = tag("preview") to tag("preview band")
        edgeToEdge(band, phone)
        assertTrue("$picture", picture.wide < phone - 1)
        assertEquals(phone / 2, (picture.left + picture.right).value / 2, 0.5f)
        assertEquals(band.top.value, picture.top.value, 0.5f)
        assertEquals(band.bottom.value, picture.bottom.value, 0.5f)
    }

    @Test
    fun with_the_keyboard_up_an_upright_screen_is_alone_in_the_middle_of_its_band() {
        size = 720 to 1280
        show()
        compose.insets(compose.activity, navigation = 0, keyboard = 300)
        middle(384f)
        assertEquals(9 / 16f, tag("preview").wide / tag("preview").high, 0.02f)
        compose.onNodeWithContentDescription("Full screen").assertDoesNotExist()
    }

    @Test
    @Config(qualifiers = "w1400dp-h876dp-land-xhdpi")
    fun on_a_tablet_lying_down_both_stay_with_the_keyboard_up() {
        show()
        compose.insets(compose.activity, navigation = 0, keyboard = 380, status = 28)
        assertTrue(tag("preview").toString(), tag("preview").high >= 180)
        assertTrue(tag("touchpad").toString(), tag("touchpad").high >= 190)
        assertTrue(tag("touchpad").bottom.value <= 876 - 380)
        assertTrue(text("Ctrl").left >= tag("touchpad").right)
        assertTrue(text("Esc").bottom.value <= 876 - 380)
    }

    @Test
    fun an_upright_screen_is_as_high_as_a_wide_one_would_be() {
        show()
        val wide = tag("preview band")
        size = 720 to 1280
        compose.waitForIdle()
        middle(384f)
        assertEquals(wide, tag("preview band"))
        assertEquals(9 / 16f, tag("preview").wide / tag("preview").high, 0.02f)
    }

    @Test
    fun other_wide_screens_run_from_edge_to_edge_too() {
        show()
        for ((wide, high) in listOf(1152 to 720, 1680 to 720)) {
            size = wide to high
            compose.waitForIdle()
            edgeToEdge(tag("preview"), 384f)
            assertEquals(384f * high / wide, tag("preview").high, 0.5f)
            allRows()
        }
    }

    private val hint = "Drag to move.\nTap to click."

    /** What is written on the touch area is all there, or not at all. */
    private fun whole(label: String): Boolean {
        val node = compose.onNodeWithText(label, useUnmergedTree = true)
        if (!node.fetchSemanticsNode().layoutInfo.isPlaced) return false
        val (at, pad) = node.getUnclippedBoundsInRoot() to tag("touchpad")
        assertTrue("$label $at in $pad", at.top >= pad.top && at.bottom <= pad.bottom)
        val laid = mutableListOf<TextLayoutResult>()
        node.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { get -> get(laid) }
        assertTrue(label, !laid.single().isLineEllipsized(laid.single().lineCount - 1))
        assertEquals(label, label.lines().size, laid.single().lineCount)
        return true
    }

    @Test
    fun a_high_area_says_everything() {
        show()
        assertTrue(whole(hint) && whole("Scroll"))
    }

    @Test
    @Config(qualifiers = "w360dp-h735dp-xhdpi")
    fun a_low_area_says_what_there_is_room_for() {
        show()
        assertTrue(whole(hint))
        assertTrue("the word goes, the arrows stay", !whole("Scroll"))
    }

    @Test
    @Config(qualifiers = "w360dp-h660dp-xhdpi")
    fun the_lowest_area_still_says_what_it_is_for() {
        show()
        assertTrue(whole(hint))
        assertTrue(!whole("Scroll"))
    }

    private fun places() = listOf(tag("preview"), tag("preview band"), tag("touchpad"))

    @Test
    fun words_have_the_same_place_and_nothing_jumps() {
        show()
        val showing = places()
        phase = ScreenPhase.Connecting
        compose.waitForIdle()
        assertEquals(showing, places())
        edgeToEdge(tag("preview band"), 384f)
    }

    @Test
    fun nor_does_it_with_a_screen_of_another_shape_that_is_known() {
        for ((screen, picture) in listOf((1920 to 1200) to (1152 to 720), (1080 to 1920) to (406 to 720))) {
            told = screen
            size = picture
            phase = ScreenPhase.Showing
            if (screen.first == 1920) show() else compose.waitForIdle()
            val showing = places()
            phase = ScreenPhase.Connecting
            compose.waitForIdle()
            places().zip(showing).forEach { (now, before) ->
                assertEquals(before.top.value, now.top.value, 0.5f)
                assertEquals(before.bottom.value, now.bottom.value, 0.5f)
                assertEquals(before.left.value, now.left.value, 0.5f)
            }
        }
    }

    @Test
    fun while_typing_nothing_jumps_either() {
        show()
        compose.insets(compose.activity, navigation = 0, keyboard = 300)
        val showing = places()
        phase = ScreenPhase.Connecting
        compose.waitForIdle()
        assertEquals(showing, places())
    }

    @Test
    fun the_words_are_tapped_right_up_to_the_phone_s_edge() {
        waiting = true
        show()
        edgeToEdge(tag("preview band"), 384f)
        compose.onNodeWithTag("preview band").performTouchInput {
            click(Offset(2f, 2f))
            click(Offset(width - 2f, height - 2f))
        }
        assertEquals(2, started)
    }

    private fun pixels(tag: String): Bitmap = compose.onNodeWithTag(tag).captureToImage().asAndroidBitmap()
        .copy(Bitmap.Config.ARGB_8888, false)

    @Test
    fun the_corners_are_sharp_and_there_is_no_line_around_it() {
        phase = ScreenPhase.Connecting
        show()
        val seen = pixels("preview")
        // Away from the words.
        val plain = seen.getPixel(seen.width / 2, seen.height / 4)
        for (x in listOf(0, 1, seen.width / 2, seen.width - 2, seen.width - 1)) {
            for (y in listOf(0, 1, seen.height / 3, seen.height - 2, seen.height - 1)) {
                assertEquals("$x, $y", plain, seen.getPixel(x, y))
            }
        }
    }

    /** The tip of the PC's pointer, as a share of the picture's width and height. */
    private fun tip(): Pair<Float, Float> {
        val seen = pixels("preview")
        for (y in 0 until seen.height) for (x in 0 until seen.width) {
            // White inside a thin black line. The picture itself is empty here.
            val color = seen.getPixel(x, y)
            if (Color.alpha(color) == 255 && Color.luminance(color) > 0.7f) {
                return x / seen.width.toFloat() to y / seen.height.toFloat()
            }
        }
        error("no pointer")
    }

    private fun pointsRight() {
        val (x, y) = tip()
        assertEquals(0.25f, x, 0.03f)
        assertEquals(0.5f, y, 0.03f)
    }

    @Test
    fun the_pointer_is_in_its_place_from_edge_to_edge() {
        show(pointer = 0.25f to 0.5f)
        edgeToEdge(tag("preview"), 384f)
        pointsRight()
    }

    @Test
    fun the_pointer_is_in_its_place_on_an_upright_screen() {
        size = 720 to 1280
        show(pointer = 0.25f to 0.5f)
        middle(384f)
        pointsRight()
    }
}
