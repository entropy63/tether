package app.tether.phone

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import app.tether.phone.link.AudioOutput
import app.tether.phone.link.Command
import app.tether.phone.link.LinkUi
import app.tether.phone.link.OutputUse
import app.tether.phone.link.Phase
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.home.outputIcon
import app.tether.phone.ui.home.outputRows
import app.tether.phone.ui.theme.TetherTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** [ids] as the PC lists them; [now] is in use. */
private fun outputs(ids: String, now: Char?) = ids.map { AudioOutput("$it", "Output $it", it == now) }

class OutputRowsTest {
    private fun rows(ids: String, now: Char?, before: Char? = null) =
        outputRows(outputs(ids, now), before?.toString()).joinToString("") { it.id }

    @Test
    fun one_or_two_are_all_there() {
        assertEquals("", rows("", null))
        assertEquals("a", rows("a", 'a'))
        assertEquals("ab", rows("ab", 'a'))
        assertEquals("ab", rows("ab", 'b', 'a'))
        assertEquals("ab", rows("ab", null))
    }

    @Test
    fun the_one_in_use_and_the_one_before_it_in_the_pcs_order() {
        assertEquals("bd", rows("abcde", 'b', 'd'))
        assertEquals("bd", rows("abcde", 'd', 'b'))
    }

    @Test
    fun without_an_earlier_one_or_with_one_that_is_gone_the_first_other() {
        assertEquals("ab", rows("abcde", 'a'))
        assertEquals("ad", rows("abcde", 'd'))
        assertEquals("ad", rows("abcde", 'd', 'x'))
        // Its own name twice is no other.
        assertEquals("ad", rows("abcde", 'd', 'd'))
        // None is in use: the one used before, still.
        assertEquals("ac", rows("abcde", null, 'c'))
        assertEquals("ab", rows("abcde", null))
    }

    /** Whatever is tapped, both rows stay where they are. */
    @Test
    fun a_tap_moves_nothing() {
        for (now in "abcde") for (before in "abcdex") {
            if (now == before) continue
            val shown = rows("abcde", now, before)
            val tapped = shown.first { it != now }
            val use = OutputUse("$now", "$before").seen("$tapped")
            assertEquals(shown, rows("abcde", tapped, use.before!!.single()))
        }
    }

    @Test
    fun only_a_change_is_learnt() {
        val first = OutputUse().seen("a")
        assertEquals(OutputUse("a", null), first)
        assertEquals(first, first.seen("a"))
        assertEquals(first, first.seen(null))
        assertEquals(OutputUse("b", "a"), first.seen("b"))
    }

    @Test
    fun a_picture_for_each() {
        listOf("TV", "TV (HDMI)", "Living room tv", "Samsung-TV").forEach {
            assertEquals(it, R.drawable.ic_tv, outputIcon(it))
        }
        listOf("Headphones", "TV Headphones", "Earbuds").forEach { assertEquals(it, R.drawable.ic_headphones, outputIcon(it)) }
        listOf("Speakers", "ATVIO", "TVs", "Monitor").forEach { assertEquals(it, R.drawable.ic_speaker, outputIcon(it)) }
    }
}

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class OutputTileTest {
    @get:Rule val compose = createComposeRule()

    private val sent = mutableListOf<Command>()
    private var link by mutableStateOf(pc(emptyList()))
    private var text by mutableStateOf(1f)

    private fun pc(outputs: List<AudioOutput>, before: String? = null, phase: Phase = Phase.Online): LinkUi {
        val state = SampleState.copy(outputs = outputs)
        return LinkUi(phase, "My-PC", state.takeIf { phase == Phase.Online }, state, outputBefore = before)
    }

    private fun show(first: LinkUi) {
        link = first
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, text)) {
                TetherTheme(dark = true) { HomeScreen(homeUi(link), HomeActions(run = { sent += it })) }
            }
        }
        compose.waitForIdle()
    }

    private fun inTile(name: String): SemanticsNodeInteraction =
        compose.onNode(hasText(name) and hasAnyAncestor(hasTestTag("outputs")))

    private fun place(name: String) = inTile(name).fetchSemanticsNode().boundsInRoot

    private fun height() = compose.onNodeWithTag("outputs").fetchSemanticsNode().size.height

    @Test
    fun a_tapped_row_stays_under_the_finger() {
        show(pc(outputs("abcde", 'd'), before = "b"))
        val places = place("Output b") to place("Output d")
        inTile("Output d").assertIsSelected()
        inTile("Output b").assertIsNotSelected().performClick()
        assertEquals(listOf<Command>(Command.SetOutput("b")), sent)
        link = pc(outputs("abcde", 'b'), before = "d")
        compose.waitForIdle()
        inTile("Output b").assertIsSelected()
        assertEquals(places, place("Output b") to place("Output d"))
        // The PC goes: nothing moves, and none is said to be in use.
        link = pc(outputs("abcde", 'b'), before = "d", phase = Phase.Off)
        compose.waitForIdle()
        inTile("Output b").assertIsNotSelected()
        assertEquals(places, place("Output b") to place("Output d"))
    }

    private val long = "Speakers of the living room behind the sofa (High Definition Audio Device)"

    @Test
    fun it_is_as_high_with_nine_long_names_as_with_two_short_ones() {
        show(pc(outputs("ab", 'a')))
        for (scale in listOf(1f, 1.3f, 2f)) {
            text = scale
            link = pc(outputs("ab", 'a'))
            compose.waitForIdle()
            val two = height()
            link = pc(outputs("abcdefghi", 'a'))
            compose.waitForIdle()
            assertEquals("nine at $scale", two, height())
            link = pc(outputs("abcdefghi", 'a').map { it.copy(name = "$long ${it.id}") })
            compose.waitForIdle()
            assertEquals("long names at $scale", two, height())
        }
    }

    @Test
    fun a_long_name_is_one_line_to_the_eye_and_whole_to_a_screen_reader() {
        show(pc(outputs("ab", 'a').map { it.copy(name = "$long ${it.id}") }))
        val row = inTile("$long a")
        val laid = mutableListOf<TextLayoutResult>()
        row.fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action!!(laid)
        assertEquals(1, laid.single().lineCount)
        assertTrue(laid.single().isLineEllipsized(0))
    }

    @Test
    fun all_of_them_are_behind_a_link_from_the_third_on() {
        show(pc(outputs("a", 'a')))
        compose.onNodeWithTag("all outputs").assertDoesNotExist()
        link = pc(outputs("ab", 'a'))
        compose.onNodeWithTag("all outputs").assertDoesNotExist()
        link = pc(outputs("abc", 'a'))
        compose.onNodeWithTag("all outputs").assertExists()
        link = pc(outputs("abc", 'a'), phase = Phase.Off)
        compose.onNodeWithTag("all outputs").performClick()
        compose.onNodeWithText("Sound output").assertDoesNotExist()
    }

    private fun inSheet(name: String) = compose.onNode(hasText(name) and hasAnyAncestor(hasTestTag("every output")))

    @Test
    fun the_sheet_has_every_output_and_a_tap_chooses_and_closes_it() {
        show(pc(outputs("abcde", 'b')))
        compose.onNodeWithTag("all outputs").performClick()
        compose.onNodeWithText("Sound output").assertIsDisplayed()
        "abcde".forEach { inSheet("Output $it").assertExists() }
        inSheet("Output b").assertIsSelected()
        // One is pulled out while the sheet is open.
        link = pc(outputs("abde", 'b'))
        inSheet("Output c").assertDoesNotExist()
        inSheet("Output e").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(listOf<Command>(Command.SetOutput("e")), sent)
        compose.onNodeWithText("Sound output").assertDoesNotExist()
    }

    @Test
    fun the_sheet_goes_with_the_pc() {
        show(pc(outputs("abc", 'a')))
        compose.onNodeWithTag("all outputs").performClick()
        link = pc(outputs("abc", 'a'), phase = Phase.Off)
        compose.waitForIdle()
        compose.onNodeWithText("Sound output").assertDoesNotExist()
        // It does not come back by itself.
        link = pc(outputs("abc", 'a'))
        compose.waitForIdle()
        compose.onNodeWithText("Sound output").assertDoesNotExist()
    }

    /** A finger on [name] in the list called [tag], which it does not leave while [change] happens. */
    private fun pressWhile(tag: String, name: String, change: () -> Unit) {
        val list = compose.onNodeWithTag(tag)
        val row = compose.onNode(hasText(name) and hasAnyAncestor(hasTestTag(tag))).fetchSemanticsNode().boundsInRoot
        val at = row.center - list.fetchSemanticsNode().boundsInRoot.topLeft
        list.performTouchInput { down(at) }
        change()
        compose.waitForIdle()
        list.performTouchInput { up() }
        compose.waitForIdle()
    }

    /** The pressed one may still be sent, if it is there. */
    private fun wrong(pressed: String) = sent - Command.SetOutput(pressed)

    @Test
    fun a_press_in_the_sheet_does_not_end_on_the_one_that_moves_up() {
        show(pc(outputs("abcde", 'a')))
        compose.onNodeWithTag("all outputs").performClick()
        pressWhile("every output", "Output b") { link = pc(outputs("acde", 'a')) }
        assertEquals(emptyList<Command>(), wrong("b"))
        // The next press is as ever.
        pressWhile("every output", "Output c") { }
        assertEquals(listOf<Command>(Command.SetOutput("c")), sent)
    }

    @Test
    fun a_press_in_the_sheet_does_not_end_on_the_one_that_moves_down() {
        show(pc(outputs("acde", 'a')))
        compose.onNodeWithTag("all outputs").performClick()
        pressWhile("every output", "Output d") { link = pc(outputs("abcde", 'a')) }
        assertEquals(emptyList<Command>(), wrong("d"))
    }

    @Test
    fun a_press_in_the_tile_does_not_end_on_the_one_that_takes_its_place() {
        show(pc(outputs("abc", 'a'), before = "b"))
        pressWhile("outputs", "Output b") { link = pc(outputs("ac", 'a'), before = "b") }
        assertEquals(emptyList<Command>(), wrong("b"))
        pressWhile("outputs", "Output c") { }
        assertEquals(listOf<Command>(Command.SetOutput("c")), sent)
    }

    @Test
    fun a_press_in_the_tile_does_not_end_on_the_one_picked_at_the_pc() {
        show(pc(outputs("abcd", 'd'), before = "b"))
        pressWhile("outputs", "Output b") { link = pc(outputs("abcd", 'a'), before = "d") }
        assertEquals(emptyList<Command>(), wrong("b"))
    }

    private fun titleSize(): Float {
        val laid = mutableListOf<TextLayoutResult>()
        inTile("Output").fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action!!(laid)
        return laid.single().layoutInput.density.fontScale
    }

    @Test
    fun the_title_is_held_back_only_beside_the_link() {
        text = 2f
        show(pc(outputs("ab", 'a')))
        assertEquals(2f, titleSize())
        link = pc(outputs("abc", 'a'))
        compose.waitForIdle()
        assertEquals(1.15f, titleSize())
    }
}
