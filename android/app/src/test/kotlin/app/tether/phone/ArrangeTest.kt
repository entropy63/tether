package app.tether.phone

import android.net.ConnectivityManager
import android.view.View
import android.view.ViewConfiguration
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Composer
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.CompositionTracer
import androidx.compose.runtime.InternalComposeTracingApi
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.hapticfeedback.HapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpRect
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.tether.phone.ui.keys.ArrangeScreen
import app.tether.phone.ui.keys.PadLayout
import app.tether.phone.ui.keys.PadRow
import app.tether.phone.ui.keys.PadRow.Clicks
import app.tether.phone.ui.keys.PadRow.Keyboard
import app.tether.phone.ui.keys.PadRow.Keys
import app.tether.phone.ui.keys.PadRow.Modifiers
import app.tether.phone.ui.keys.PadRow.Pad
import app.tether.phone.ui.keys.Strip
import app.tether.phone.ui.theme.TetherTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class ArrangeTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()
    private var saved: PadLayout? = null
    private var cancelled = 0
    private var start = PadLayout()
    private var room by mutableFloatStateOf(700f)

    private val screen = @Composable {
        view = LocalView.current
        TetherTheme(dark = true) { ArrangeScreen(start, room, { saved = it }, { cancelled++ }) }
    }
    private lateinit var view: View

    private fun done(): PadLayout {
        compose.onNodeWithText("Done").performClick()
        return saved!!
    }

    private fun act(row: PadRow, label: String) {
        val actions = compose.onNodeWithTag("row ${row.id}").fetchSemanticsNode()
            .config[SemanticsActions.CustomActions]
        compose.runOnUiThread { actions.single { it.label == label }.action() }
        compose.waitForIdle()
    }

    private fun drag(tag: String, by: Dp) {
        compose.onNodeWithTag(tag).performScrollTo().performTouchInput {
            down(center)
            repeat(10) { moveBy(Offset(0f, by.toPx() / 10)) }
            up()
        }
        compose.waitForIdle()
    }

    private fun bounds(tag: String) = compose.onNodeWithTag(tag).getUnclippedBoundsInRoot()

    @Test
    fun a_row_is_dragged_to_another_place() {
        compose.setContent(screen)
        drag("grip modifiers", (-80).dp)
        assertEquals(listOf(Pad, Modifiers, Clicks, Keys, Keyboard), done().order)
    }

    @Test
    fun a_row_is_hidden_and_shown_and_the_area_has_no_eye() {
        compose.setContent(screen)
        compose.onNodeWithContentDescription("Hide ${Keys.label}").performClick()
        compose.onNodeWithContentDescription("Show ${Keys.label}").assertExists()
        compose.onNodeWithContentDescription("Hide ${Pad.label}").assertDoesNotExist()
        assertEquals(setOf(Keys), done().hidden)
    }

    @Test
    fun the_area_is_pulled_bigger_and_smaller_within_its_limits() {
        compose.setContent(screen)
        drag("resize", 60.dp)
        // Less what the finger moves before it counts as a drag.
        assertTrue("${done().padHeight}", done().padHeight!! in 370..392)
        drag("resize", 600.dp)
        assertEquals(454, done().padHeight)
        repeat(3) { drag("resize", (-200).dp) }
        assertEquals(160, done().padHeight)
    }

    @Test
    fun the_strip_goes_left_right_or_away() {
        compose.setContent(screen)
        compose.onNodeWithText("Left").performClick()
        assertEquals(Strip.Left, done().strip)
        compose.onNodeWithText("Off").performClick()
        assertEquals(Strip.Off, done().strip)
        compose.onNodeWithTag("strip").assertDoesNotExist()
    }

    @Test
    fun everything_goes_back_and_cancel_keeps_nothing() {
        compose.setContent(screen)
        act(Pad, "Move down")
        compose.onNodeWithText("Put everything back").performScrollTo().performClick()
        assertEquals(PadLayout(), done())
        saved = null
        compose.onNodeWithText("Cancel").performClick()
        assertEquals(1, cancelled)
        assertNull(saved)
    }

    @Test
    fun a_screen_reader_can_do_all_of_it() {
        compose.setContent(screen)
        act(Keyboard, "Move up")
        act(Clicks, "Hide")
        act(Pad, "Bigger")
        val now = done()
        assertEquals(listOf(Pad, Clicks, Modifiers, Keyboard, Keys), now.order)
        assertEquals(setOf(Clicks), now.hidden)
        assertEquals(350, now.padHeight)
        act(Clicks, "Show")
        act(Pad, "Smaller")
        assertEquals(330 to emptySet<PadRow>(), done().let { it.padHeight to it.hidden })
    }

    @Test
    fun turning_the_phone_keeps_the_draft() {
        val turning = StateRestorationTester(compose)
        turning.setContent(screen)
        act(Pad, "Move down")
        turning.emulateSavedInstanceStateRestore()
        assertEquals(listOf(Clicks, Pad, Modifiers, Keys, Keyboard), done().order)
    }

    @Test
    fun every_handle_can_be_touched_on_48_dp() {
        compose.setContent(screen)
        (PadRow.entries.map { "grip ${it.id}" } + "resize").forEach {
            val at = bounds(it)
            assertTrue(it, (at.right - at.left).value >= 48 && (at.bottom - at.top).value >= 48)
        }
    }

    @Test
    @Config(qualifiers = "w823dp-h384dp-land-xhdpi")
    fun lying_down_it_scrolls_and_does_not_shrink_the_area() {
        compose.setContent(screen)
        compose.onNodeWithText("Put everything back").performScrollTo().assertIsDisplayed()
        assertEquals(PadLayout(), done())
    }

    /** What a finger goes before it counts as a drag. */
    private val slop get() = ViewConfiguration.get(compose.activity).scaledTouchSlop / compose.density.density

    @Test
    fun a_row_has_one_stop_for_a_screen_reader_and_its_eye_another() {
        compose.setContent(screen)
        for (button in listOf("Left click", "Ctrl", "Esc", "Show keyboard", "Scroll", "Pull to resize")) {
            compose.onNodeWithText(button).assertDoesNotExist()
        }
        for (row in PadRow.entries - Pad) {
            compose.onNodeWithTag("row ${row.id}")
                .assert(hasContentDescription(row.label))
                .assert(SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, "Shown"))
        }
    }

    private fun press(tag: String, finger: Int = 0) {
        compose.onNodeWithTag(tag).performTouchInput { down(finger, center) }
    }

    /** The first move of a finger, without what does not count. */
    private fun begin(by: Dp, finger: Int = 0) = move(if (by < 0.dp) by - slop.dp else by + slop.dp, finger)

    private fun move(by: Dp, finger: Int = 0) {
        compose.onRoot().performTouchInput { repeat(10) { moveBy(finger, Offset(0f, by.toPx() / 10)) } }
        compose.waitForIdle()
    }

    private fun lift(finger: Int = 0) {
        compose.onRoot().performTouchInput { up(finger) }
        compose.waitForIdle()
    }

    @Test
    fun a_dashed_gap_shows_where_a_lifted_row_lands() {
        compose.setContent(screen)
        val place = bounds("row clicks")
        press("grip modifiers")
        compose.waitForIdle()
        compose.onNodeWithTag("gap").assert(notPlaced)
        begin((-60).dp)
        // It is where the row above was, which has made room for it.
        val gap = bounds("gap")
        assertEquals(place.top.value, gap.top.value, 1f)
        assertEquals(50f, (gap.bottom - gap.top).value, 1f)
        assertEquals(gap.bottom.value + 10, bounds("row clicks").top.value, 1f)
        lift()
        compose.onNodeWithTag("gap").assert(notPlaced)
        assertEquals(place.top.value, bounds("row modifiers").top.value, 1f)
    }

    private val notPlaced = SemanticsMatcher("is not placed") { !it.layoutInfo.isPlaced }

    @Test
    fun a_second_finger_on_another_grip_or_the_bar_changes_nothing() {
        compose.setContent(screen)
        press("grip modifiers")
        move((-70).dp)
        press("grip keyboard", 1)
        move((-150).dp, 1)
        lift(1)
        press("resize", 1)
        move((-50).dp, 1)
        lift(1)
        act(Keyboard, "Move up")
        lift()
        assertEquals(PadLayout(listOf(Pad, Modifiers, Clicks, Keys, Keyboard)), done())
        // And the other way round.
        press("resize")
        begin((-40).dp)
        press("grip keyboard", 1)
        move((-150).dp, 1)
        lift(1)
        lift()
        assertEquals(listOf(Pad, Modifiers, Clicks, Keys, Keyboard), done().order)
        assertEquals(290, done().padHeight)
    }

    @Test
    fun done_and_back_in_the_middle_of_a_drag_leave_it_whole() {
        compose.setContent(screen)
        press("grip modifiers")
        move((-70).dp)
        compose.onNodeWithText("Done").performTouchInput {
            down(1, center)
            up(1)
        }
        compose.waitForIdle()
        assertEquals("what the gap showed", listOf(Pad, Modifiers, Clicks, Keys, Keyboard), saved!!.order)
        move(200.dp)
        lift()
        assertEquals(listOf(Pad, Modifiers, Clicks, Keys, Keyboard), done().order)
        press("grip keyboard")
        begin((-40).dp)
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
        assertEquals(1, cancelled)
        lift()
        assertEquals("what the gap showed", listOf(Pad, Modifiers, Clicks, Keyboard, Keys), done().order)
    }

    @Test
    fun a_finger_that_lifts_outside_the_window_or_is_taken_away_still_lets_go() {
        compose.setContent(screen)
        press("grip clicks")
        move((-2_000).dp)
        lift()
        assertEquals(listOf(Clicks, Pad, Modifiers, Keys, Keyboard), done().order)
        press("grip clicks")
        move(20.dp)
        compose.onRoot().performTouchInput { cancel() }
        compose.waitForIdle()
        compose.onNodeWithTag("gap").assert(notPlaced)
        drag("grip keyboard", (-60).dp)
        assertEquals(listOf(Clicks, Pad, Modifiers, Keyboard, Keys), done().order)
    }

    /** What a phone that is turned does to a drag. */
    @Test
    fun turning_in_the_middle_of_a_drag_keeps_the_draft_whole() = turningKeepsTheDraft(700f)

    @Test
    fun and_so_does_turning_when_the_room_changes_with_it() = turningKeepsTheDraft(680f)

    private fun turningKeepsTheDraft(roomThen: Float) {
        var size by mutableStateOf(DpSize(412.dp, 800.dp))
        compose.setContent {
            Box(Modifier.fillMaxSize(), Alignment.TopStart) { Box(Modifier.requiredSize(size)) { screen() } }
        }
        press("grip modifiers")
        move((-70).dp)
        size = DpSize(412.dp, 380.dp)
        room = roomThen
        compose.waitForIdle()
        move(5.dp)
        lift()
        // What the gap showed.
        assertEquals(PadLayout(listOf(Pad, Modifiers, Clicks, Keys, Keyboard)), done())
        // And everything still answers.
        size = DpSize(412.dp, 800.dp)
        compose.waitForIdle()
        compose.onNodeWithText("Put everything back").performScrollTo().performClick()
        drag("grip keyboard", (-60).dp)
        assertEquals(listOf(Pad, Clicks, Modifiers, Keyboard, Keys), done().order)
    }

    @Test
    @Config(qualifiers = "w412dp-h420dp-xhdpi")
    fun the_list_goes_on_by_itself_near_an_edge_and_stops_away_from_it() {
        compose.setContent(screen)
        val list = compose.onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange))
        fun scrolled() = list.fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange].value()
        val end = list.fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange].maxValue()
        press("grip pad")
        // Held still away from the edges: this only ends because nothing runs.
        move(20.dp)
        assertEquals(0f, scrolled(), 0f)
        move(160.dp)
        assertEquals("to its end", end, scrolled(), 0f)
        val row = bounds("row pad")
        move(1.dp)
        assertEquals("the row is still under the finger", row.top.value + 1, bounds("row pad").top.value, 1f)
        lift()
        assertEquals(Pad, done().order.last())
        // And up again, all in one go.
        press("grip pad")
        move((-250).dp)
        assertEquals(0f, scrolled(), 0f)
        lift()
        assertEquals(PadRow.entries.toList(), done().order)
    }

    @Test
    @Config(qualifiers = "w412dp-h420dp-xhdpi")
    fun a_swipe_on_a_row_beside_its_grip_scrolls_the_list() {
        compose.setContent(screen)
        for (tag in listOf("row pad", "row clicks", "row keys", "row keyboard")) {
            val row = compose.onNodeWithTag(tag).performScrollTo()
            compose.waitForIdle()
            val before = bounds(tag).top
            val down = tag == "row keyboard"
            row.performTouchInput {
                val from = Offset(centerX * 1.2f, if (tag == "row pad") 200f else centerY)
                down(from)
                repeat(5) { moveBy(Offset(0f, (if (down) 10 else -10).dp.toPx())) }
                up()
            }
            compose.waitForIdle()
            assertTrue(tag, if (down) bounds(tag).top > before + 20.dp else bounds(tag).top < before - 20.dp)
        }
        assertEquals(PadLayout(), done())
    }

    @Test
    fun a_hidden_row_gives_its_room_and_a_shown_one_leaves_what_was_saved() {
        compose.setContent(screen)
        compose.onNodeWithContentDescription("Hide ${Clicks.label}").performClick()
        drag("resize", 400.dp)
        // 454 and the row's 56 with its gap.
        assertEquals(520, done().padHeight)
        compose.onNodeWithContentDescription("Show ${Clicks.label}").performScrollTo().performClick()
        assertEquals(520, done().padHeight)
        // Drawn as "Keys & mouse" draws it, and no higher than that.
        assertEquals(454f + 13, bounds("row pad").let { it.bottom - it.top }.value, 1f)
        act(Pad, "Bigger")
        assertEquals(520, done().padHeight)
        press("resize")
        begin((-40).dp)
        lift()
        assertEquals(454 - 40, done().padHeight)
    }

    @Test
    fun done_with_nothing_changed_gives_back_what_there_was() {
        start = PadLayout(padHeight = 600, strip = Strip.Off, hidden = setOf(Keys))
        compose.setContent(screen)
        assertEquals(start, done())
    }

    @Test
    fun a_height_that_was_only_the_default_is_not_saved() {
        // Less than the default: "Keys & mouse" draws the area smaller.
        room = 500f
        compose.setContent(screen)
        assertEquals(PadLayout(), done())
        act(Keys, "Hide")
        drag("grip keyboard", (-70).dp)
        assertNull(done().padHeight)
        assertEquals(500f - 192 + 13, bounds("row pad").let { it.bottom - it.top }.value, 1f)
    }

    @Test
    fun the_strip_is_on_the_side_it_says_also_from_right_to_left() {
        for (direction in LayoutDirection.entries) sideOf(direction)
    }

    private var direction by mutableStateOf(LayoutDirection.Ltr)
    private var shown = false

    private fun sideOf(way: LayoutDirection) {
        direction = way
        if (!shown) {
            compose.setContent { CompositionLocalProvider(LocalLayoutDirection provides direction) { screen() } }
        }
        shown = true
        compose.waitForIdle()
        val middle = 412.dp / 2
        compose.onNodeWithText("Left").performClick()
        assertTrue("$way", bounds("strip").right < middle)
        val names = listOf("Left", "Right", "Off").map { compose.onNodeWithText(it).getUnclippedBoundsInRoot().left }
        assertEquals("$way", names.sorted(), names)
        compose.onNodeWithText("Right").performClick()
        assertTrue("$way", bounds("strip").left > middle)
    }

    private fun said() =
        compose.onNodeWithTag("row pad").fetchSemanticsNode().config[SemanticsProperties.StateDescription]

    @Test
    fun a_screen_reader_hears_how_high_the_area_is() {
        compose.setContent(screen)
        // From 160 to 454.
        assertEquals("Height 58 percent", said())
        act(Pad, "Bigger")
        assertEquals("Height 65 percent", said())
        act(Pad, "Smaller")
        act(Pad, "Smaller")
        assertEquals("Height 51 percent", said())
        repeat(10) { act(Pad, "Bigger") }
        assertEquals("Height 100 percent", said())
        repeat(20) { act(Pad, "Smaller") }
        assertEquals("Height 0 percent", said())
        // The most is higher without a row.
        act(Pad, "Bigger")
        act(Clicks, "Hide")
        assertEquals("Height 6 percent", said())
    }

    @Test
    fun with_room_for_one_height_only_that_is_all_of_it() {
        room = 300f
        compose.setContent(screen)
        assertEquals("Height 100 percent", said())
    }

    /** Where a finger is not taken for Android's Back, in dp. */
    private fun kept(): List<DpRect> = compose.runOnIdle {
        val density = compose.density
        view.systemGestureExclusionRects.filter { !it.isEmpty }.sortedBy { it.top }.map {
            with(density) { DpRect(it.left.toDp(), it.top.toDp(), it.right.toDp(), it.bottom.toDp()) }
        }
    }

    private fun assertKept(rows: List<PadRow>) {
        val kept = kept()
        val grips = rows.map { bounds("grip ${it.id}") }
        assertEquals("$kept", rows.size, kept.size)
        // Android takes no more than 200 dp along an edge, and then only the lowest.
        assertTrue("$kept", kept.sumOf { (it.bottom - it.top).value.toDouble() } <= 200)
        kept.zip(grips).forEach { (at, grip) ->
            assertEquals(grip.left.value, at.left.value, 0.6f)
            assertEquals(grip.right.value, at.right.value, 0.6f)
            assertEquals((grip.top + grip.bottom).value / 2, (at.top + at.bottom).value / 2, 0.6f)
            assertTrue("$at", at.bottom - at.top >= 38.dp)
        }
    }

    @Test
    fun a_finger_on_a_grip_is_not_taken_for_back() {
        compose.setContent(screen)
        assertKept(PadRow.entries)
        press("grip modifiers")
        compose.waitForIdle()
        // While the row is moved nothing of it is told to Android; it asked when the finger came.
        begin((-60).dp)
        assertEquals(emptyList<DpRect>(), kept())
        lift()
        assertKept(listOf(Pad, Modifiers, Clicks, Keys, Keyboard))
        drag("resize", 60.dp)
        assertKept(listOf(Pad, Modifiers, Clicks, Keys, Keyboard))
    }

    @Test
    fun a_finger_on_a_grip_is_not_taken_for_back_from_right_to_left() {
        compose.setContent { CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) { screen() } }
        assertEquals(412f, bounds("grip pad").right.value, 0.6f)
        assertKept(PadRow.entries)
    }

    @Test
    @Config(qualifiers = "w412dp-h420dp-xhdpi")
    fun a_grip_out_of_sight_keeps_nothing_from_android() {
        compose.setContent(screen)
        assertKept(listOf(Pad))
        compose.onNodeWithText("Put everything back").performScrollTo()
        compose.waitForIdle()
        val top = bounds("grip pad").bottom
        assertTrue("$top", top < 60.dp)
        assertKept(PadRow.entries - Pad)
    }

    @Test
    fun it_shakes_at_the_start_and_with_each_place() {
        var shakes = 0
        val haptic = object : HapticFeedback {
            override fun performHapticFeedback(hapticFeedbackType: HapticFeedbackType) { shakes++ }
        }
        compose.setContent { CompositionLocalProvider(LocalHapticFeedback provides haptic) { screen() } }
        compose.waitForIdle()
        assertEquals(0, shakes)
        press("grip keyboard")
        begin((-10).dp)
        assertEquals(1, shakes)
        move((-35).dp)
        assertEquals(2, shakes)
        move((-10).dp)
        assertEquals(2, shakes)
        lift()
        assertEquals(2, shakes)
    }

    @OptIn(InternalComposeTracingApi::class)
    @Test
    fun a_drag_composes_no_row_again_until_one_changes_its_place() {
        compose.setContent(screen)
        var rows = 0
        Composer.setTracer(object : CompositionTracer {
            override fun isTraceInProgress() = true
            override fun traceEventEnd() = Unit
            override fun traceEventStart(key: Int, dirty1: Int, dirty2: Int, info: String) {
                if ("ArrangeRow" in info) rows++
            }
        })
        try {
            press("grip keyboard")
            begin((-4).dp)
            assertTrue("$rows: it was lifted", rows in 1..5)
            rows = 0
            move((-10).dp)
            assertEquals(0, rows)
            move((-20).dp)
            assertTrue("$rows: another place", rows in 0..5)
            lift()
            press("resize")
            begin((-4).dp)
            rows = 0
            move((-40).dp)
            assertEquals("pulling the bar", 0, rows)
            assertNotEquals("Height 58 percent", said())
            lift()
        } finally {
            Composer.setTracer(null)
        }
    }

    // Size and reach, with the real font.

    private fun everythingFits(text: Float) {
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, text)) { screen() }
        }
        val width = compose.onRoot().getUnclippedBoundsInRoot().right
        fun SemanticsNodeInteraction.reached(name: String) {
            val at = getUnclippedBoundsInRoot()
            assertTrue("$name $at", at.right - at.left >= 48.dp && at.bottom - at.top >= 48.dp)
            assertTrue("$name $at", at.left >= 0.dp && at.right <= width)
        }
        for (strip in listOf("Left", "Off", "Right")) {
            for (name in listOf("Cancel", "Done")) compose.onNodeWithText(name).assertIsDisplayed().reached(name)
            for (name in listOf("Left", "Right", "Off", "Put everything back")) {
                compose.onNodeWithText(name).performScrollTo().assertIsDisplayed().reached(name)
            }
            for (tag in PadRow.entries.map { "grip ${it.id}" } + "resize") {
                compose.onNodeWithTag(tag).performScrollTo().assertIsDisplayed().reached(tag)
            }
            for (row in PadRow.entries - Pad) {
                compose.onNodeWithContentDescription("Hide ${row.label}").performScrollTo().reached(row.label)
            }
            val words = compose.onAllNodes(
                SemanticsMatcher.keyIsDefined(SemanticsActions.GetTextLayoutResult), useUnmergedTree = true,
            )
            val count = words.fetchSemanticsNodes().size
            assertTrue("$count", count >= 21)
            repeat(count) { words[it].whole() }
            compose.onNodeWithText(strip).performScrollTo().performClick()
            compose.waitForIdle()
            if (strip == "Off") {
                compose.onNodeWithTag("strip").assertDoesNotExist()
            } else {
                val (at, off) = bounds("strip") to
                    listOf("Left", "Off").map { compose.onNodeWithText(it).getUnclippedBoundsInRoot() }
                val clear = if (strip == "Left") off[0].left - at.right else at.left - off[1].right
                // The strip is drawn 8 dp narrower than it is touched.
                assertTrue("$at, $off", clear >= (-8).dp)
            }
            // The areas to touch do not lie over one another.
            val touched = compose.onAllNodes(hasClickAction()).fetchSemanticsNodes().map { it.boundsInRoot } +
                (PadRow.entries.map { "grip ${it.id}" } + "resize")
                    .map { compose.onNodeWithTag(it).fetchSemanticsNode().boundsInRoot }
            touched.forEachIndexed { i, a ->
                touched.drop(i + 1).forEach { b ->
                    val both = a.intersect(b)
                    assertTrue("$a over $b", both.width <= 2 || both.height <= 4)
                }
            }
        }
    }

    @Test
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun it_fits() = everythingFits(1f)

    @Test
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun it_fits_with_very_large_text() = everythingFits(2f)

    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun it_fits_a_narrow_phone() = everythingFits(1f)

    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun it_fits_a_narrow_phone_with_very_large_text() = everythingFits(2f)

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun it_fits_a_small_phone_with_very_large_text() = everythingFits(2f)

    @Test
    @Config(qualifiers = "w640dp-h360dp-land-xhdpi")
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun it_fits_a_small_phone_lying_down_with_very_large_text() = everythingFits(2f)

    // The least the area can be, so that what is on it does not meet its bar.
    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun it_fits_the_smallest_area() {
        room = 300f
        everythingFits(2f)
    }
}

/** In the app itself, whose activity handles turning. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w384dp-h824dp-port-xhdpi")
class TurnedAppTest {
    private val compose = createAndroidComposeRule<MainActivity>()

    // Paired before the activity starts, and without a network: the PC would be asked for a missing key.
    @get:Rule val rules: RuleChain = RuleChain.outerRule(object : ExternalResource() {
        override fun before() {
            val app = RuntimeEnvironment.getApplication() as TetherApp
            app.store.savePaired("""{"pc":"ab","name":"My-PC"}""")
            shadowOf(app.getSystemService(ConnectivityManager::class.java)).setActiveNetworkInfo(null)
        }
    }).around(compose)

    @Test
    fun arranging_goes_on_when_the_phone_is_turned() {
        compose.onNodeWithText("Keys").performClick()
        compose.onNodeWithContentDescription("Touchpad settings").performClick()
        compose.onNodeWithText("Arrange buttons").performScrollTo().performClick()
        compose.onNodeWithContentDescription("Hide Keyboard button").performScrollTo().performClick()
        val activity = compose.activity
        for (way in listOf("w824dp-h384dp-land-xhdpi", "w384dp-h824dp-port-xhdpi")) {
            RuntimeEnvironment.setQualifiers(way)
            compose.waitForIdle()
            assertSame(activity, compose.activity)
            compose.onNodeWithTag("bottom bar").assertDoesNotExist()
            compose.onNodeWithText("Done").assertIsDisplayed()
            compose.onNodeWithContentDescription("Show Keyboard button").assertExists()
        }
        assertEquals(way(activity), "384x824")
    }

    private fun way(activity: MainActivity) =
        activity.resources.configuration.run { "${screenWidthDp}x$screenHeightDp" }
}
