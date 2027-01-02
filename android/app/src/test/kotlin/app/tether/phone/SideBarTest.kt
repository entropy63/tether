package app.tether.phone

import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Composer
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.CompositionTracer
import androidx.compose.runtime.InternalComposeTracingApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertHasClickAction
import androidx.compose.ui.test.assertHasNoClickAction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import app.tether.phone.ui.AppRoot
import app.tether.phone.ui.BarPc
import app.tether.phone.ui.LocalBottomCover
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.home.StatusDot
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/** The tabs at the side of a window that is wider than high, and the change to the bar below. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1318dp-h824dp-land-xhdpi")
class SideBarTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private val one = BarPc("My-PC", "On", StatusDot.Ok)
    private var cover = -1f

    private fun show(pc: BarPc? = one, text: Float = 1f, talk: Boolean = false, onSelect: (Tab) -> Unit = {}) {
        compose.setContent {
            val density = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(density.density, text)) {
                TetherTheme(dark = true) {
                    WithBottomBar(
                        Tab.Keys, onSelect, pc = pc,
                        talk = if (!talk) null else ({ Box(Modifier.size(52.dp).background(LocalColors.current.accent).testTag("talk")) }),
                    ) { Page() }
                }
            }
        }
        compose.waitForIdle()
    }

    @Composable
    private fun Page() {
        cover = LocalBottomCover.current.value
        Box(Modifier.fillMaxSize().testTag("page"))
    }

    private fun bounds(tag: String) = compose.onNodeWithTag(tag, useUnmergedTree = true).getUnclippedBoundsInRoot()
    private fun tab(tab: Tab) = compose.onNode(hasText(tab.label) and isSelectable())

    @Test
    fun it_is_where_the_design_has_it() {
        show(talk = true)
        val bar = bounds("side bar")
        assertEquals(12f, bar.left.value, 0.5f)
        assertEquals(92f, bar.right.value, 0.5f)
        assertEquals(6f, bar.top.value, 0.5f)
        assertEquals(824f - 12, bar.bottom.value, 0.5f)
        assertEquals(92f, bounds("page").left.value, 0.5f)
        assertEquals(1318f, bounds("page").right.value, 0.5f)
        assertEquals("nothing is over the page", 0f, cover, 0f)
        // The tabs are in the middle of it, with the name over them and the button under them.
        val first = tab(Tab.entries.first()).getUnclippedBoundsInRoot()
        val last = tab(Tab.entries.last()).getUnclippedBoundsInRoot()
        assertEquals((bar.top + bar.bottom).value / 2, (first.top + last.bottom).value / 2, 1f)
        assertTrue(bounds("pc in bar").bottom < first.top)
        assertTrue(bounds("talk").top > last.bottom)
        assertEquals((bar.left + bar.right).value / 2, (bounds("talk").left + bounds("talk").right).value / 2, 1f)
    }

    @Test
    fun a_tab_is_chosen_there() {
        val chosen = mutableListOf<Tab>()
        show(onSelect = { chosen += it })
        tab(Tab.Keys).assertIsSelected()
        Tab.entries.forEach {
            val at = tab(it).getUnclippedBoundsInRoot()
            assertTrue("${it.label}: $at", (at.bottom - at.top).value >= 48f)
            tab(it).performClick()
        }
        assertEquals(Tab.entries.toList(), chosen)
    }

    @Test
    fun with_one_pc_its_name_is_no_button_and_with_two_it_is() {
        show()
        compose.onNodeWithTag("pc in bar").assertHasNoClickAction()
    }

    @Test
    fun with_two_pcs_the_name_opens_the_list() {
        var asked = 0
        show(one.copy(choose = { asked++ }))
        val name = compose.onNodeWithTag("pc in bar")
        name.assertHasClickAction().performClick()
        assertEquals(1, asked)
        val at = name.getUnclippedBoundsInRoot()
        assertTrue("$at", (at.bottom - at.top).value >= 48f)
    }

    /** A phone lying down: the button goes first, and then the tabs move together. */
    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun on_a_phone_lying_down_all_tabs_are_there_without_scrolling() {
        show(talk = true)
        compose.onNodeWithTag("talk").assertIsNotDisplayed()
        compose.onNodeWithTag("pc in bar").assertIsDisplayed()
        val bar = bounds("side bar")
        Tab.entries.forEach {
            val at = tab(it).getUnclippedBoundsInRoot()
            assertTrue("${it.label} $at in $bar", at.top >= bar.top && at.bottom <= bar.bottom)
            assertTrue((at.bottom - at.top).value >= 48f)
        }
    }

    @Test
    @Config(qualifiers = "w640dp-h280dp-land-xhdpi")
    fun where_it_is_too_low_even_for_that_it_scrolls() {
        show(BarPc("My-PC-With-A-Long-Name", "Connecting…", StatusDot.Off), text = 2f)
        compose.insets(compose.activity, navigation = 0)
        tab(Tab.Settings).performScrollTo().assertIsDisplayed()
        tab(Tab.Home).performScrollTo().assertIsDisplayed()
    }

    @Test
    @Config(qualifiers = "w960dp-h600dp-land-xhdpi")
    fun with_text_at_200_percent_every_name_is_whole() {
        show(text = 2f, talk = true)
        for (words in Tab.entries.map { it.label } + listOf("My-PC", "On")) {
            val laid = mutableListOf<TextLayoutResult>()
            compose.onNodeWithText(words, useUnmergedTree = true)
                .performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(laid) }
            val text = laid.single()
            assertEquals(words, words.length, text.getLineEnd(text.lineCount - 1, visibleEnd = true))
            assertFalse(words, text.isLineEllipsized(text.lineCount - 1))
        }
    }

    private fun app() {
        app.pairedWith()
        compose.setContent { TetherTheme(dark = true) { AppRoot(app, FakeClipboard(), FakeCheck(available = false)) } }
        compose.waitForIdle()
    }

    /** What is beside Android's bars, a camera in the left edge, and the keyboard. */
    @Test
    fun it_keeps_clear_of_androids_bars_the_camera_and_the_keyboard() {
        app()
        compose.insets(compose.activity, navigation = 48, status = 24, camera = 30)
        var bar = bounds("side bar")
        assertEquals(30f + 12, bar.left.value, 0.5f)
        assertEquals(24f + 6, bar.top.value, 0.5f)
        assertEquals(824f - 48 - 4, bar.bottom.value, 0.5f)
        // The gesture bar is thin, and counts for some of the room under it.
        compose.insets(compose.activity, navigation = 8, status = 24)
        bar = bounds("side bar")
        assertEquals(824f - 12, bar.bottom.value, 0.5f)
        compose.insets(compose.activity, navigation = 8, status = 24, keyboard = 320)
        bar = bounds("side bar")
        assertEquals("it stays, and is shorter", 824f - 320 - 4, bar.bottom.value, 0.5f)
        Tab.entries.forEach { tab(it).assertExists() }
    }

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun on_a_phone_lying_down_the_keyboard_takes_the_bar_away() {
        app()
        compose.onNodeWithTag("side bar").assertExists()
        compose.insets(compose.activity, navigation = 0, keyboard = 200)
        compose.onNodeWithTag("side bar").assertDoesNotExist()
        compose.onNodeWithTag("bottom bar").assertDoesNotExist()
    }

    /** The bar stays while Home is edited and the buttons of Keys are arranged: its own tab ends that too. */
    @Test
    fun the_tab_one_is_on_ends_editing_and_arranging() {
        app()
        tab(Tab.Settings).performClick()
        compose.onNodeWithText("Edit Home").performScrollTo().performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("side bar").assertIsDisplayed()
        compose.onNodeWithText("Done").assertIsDisplayed()
        tab(Tab.Home).performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Done").assertDoesNotExist()
        tab(Tab.Keys).performClick()
        compose.onNodeWithContentDescription("Touchpad settings").performClick()
        compose.onNodeWithText("Arrange buttons").performScrollTo().performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Done").assertIsDisplayed()
        tab(Tab.Keys).performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Done").assertDoesNotExist()
    }

    /** The name is in the bar, and stands nowhere a second time. */
    @Test
    fun the_pages_do_not_say_the_name_again() {
        app()
        for (tab in Tab.entries.filter { it != Tab.Settings }) {
            tab(tab).performClick()
            compose.waitForIdle()
            assertEquals(tab.label, 1, compose.onAllNodes(hasText("PC", substring = true) and hasText(nameInBar())).fetchSemanticsNodes().size)
        }
    }

    private fun nameInBar(): String = app.repository.ui.value.pcName.ifBlank { "Your PC" }

    @OptIn(InternalComposeTracingApi::class)
    @Test
    fun while_the_keyboard_slides_nothing_is_composed() {
        app()
        compose.insets(compose.activity, navigation = 24)
        val composed = mutableListOf<String>()
        Composer.setTracer(object : CompositionTracer {
            override fun isTraceInProgress() = true
            override fun traceEventEnd() = Unit
            override fun traceEventStart(key: Int, dirty1: Int, dirty2: Int, info: String) { composed += info }
        })
        try {
            compose.slide(compose.activity, 0, 300, navigation = 24) { if (it <= 30) composed.clear() }
            assertEquals(emptyList<String>(), composed.distinct())
        } finally {
            Composer.setTracer(null)
        }
    }
}
