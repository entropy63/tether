package app.tether.phone

import androidx.activity.ComponentActivity
import org.junit.Assert.assertFalse
import androidx.compose.ui.unit.Density
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.tether.phone.link.Phase
import app.tether.phone.link.LinkUi
import app.tether.phone.ui.AppRoot
import app.tether.phone.ui.BottomFade
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.clip.ClipboardTab
import app.tether.phone.ui.clip.HistoryLock
import app.tether.phone.ui.clip.SetupActions
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.keys.KeysScreen
import app.tether.phone.ui.keys.KeysUi
import app.tether.phone.ui.theme.TetherTheme
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/** The bar floats over the page: nothing may stay stuck under it, and the fade is only paint. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w384dp-h824dp-xhdpi")
class BottomBarTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val many = SampleClips + (1..20).map { clip("more$it", "Note $it", ago = 3_000L + it) }

    private fun show(tab: Tab, content: @Composable () -> Unit) {
        compose.setContent { TetherTheme(dark = true) { WithBottomBar(tab, {}) { content() } } }
        compose.waitForIdle()
    }

    private fun clipboard(fake: FakeClipboard = FakeClipboard(history = many)) = show(Tab.Clipboard) {
        ClipboardTab(
            fake, HistoryLock(), FakeCheck(true), lockHistory = false, dots = true,
            turnSyncOn = {}, setup = SetupActions(), now = { CLIP_NOW }, decodeOn = Dispatchers.Unconfined,
        )
    }

    private fun bounds(tag: String) = compose.onNodeWithTag(tag).getUnclippedBoundsInRoot()
    private fun barTop(): Dp = bounds("bottom bar").top
    private fun screenBottom() = compose.onRoot().getUnclippedBoundsInRoot().bottom

    private fun toTheEnd() {
        compose.onNode(hasScrollToIndexAction()).performScrollToIndex(many.size - 1)
        compose.waitForIdle()
    }

    /** Five tabs on a narrow phone with the largest text: no name may lose a letter. */
    @Test
    @Config(qualifiers = "w360dp-h780dp-xhdpi")
    fun all_five_names_fit_with_large_text() {
        compose.setContent {
            val density = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(density.density, 2f)) {
                TetherTheme(dark = true) { WithBottomBar(Tab.Settings, {}) {} }
            }
        }
        compose.waitForIdle()
        assertEquals(5, Tab.entries.size)
        for (tab in Tab.entries) {
            val laid = mutableListOf<TextLayoutResult>()
            compose.onNodeWithText(tab.label, useUnmergedTree = true)
                .performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(laid) }
            val text = laid.single()
            assertEquals("${tab.label} is whole", tab.label.length, text.getLineEnd(0, visibleEnd = true))
            assertFalse("${tab.label} is cut off", text.isLineEllipsized(0))
        }
    }

    @Test
    fun the_list_runs_to_the_bottom_edge_and_its_last_row_scrolls_clear() {
        clipboard()
        for (navigation in listOf(0, 24, 48)) {
            compose.insets(compose.activity, navigation)
            val list = compose.onNode(hasScrollToIndexAction()).getUnclippedBoundsInRoot()
            assertEquals(screenBottom(), list.bottom)
            assertEquals(screenBottom(), bounds("bottom fade").bottom)
            assertEquals("above Android's buttons", screenBottom() - navigation.dp - 12.dp, bounds("bottom bar").bottom)
            toTheEnd()
            assertTrue(bounds("row more20").bottom <= barTop() - 20.dp)
        }
    }

    @Test
    fun a_row_under_the_fade_still_takes_a_tap() {
        val fake = FakeClipboard(history = many)
        clipboard(fake)
        val fade = bounds("bottom fade")
        // The row that reaches into the fade above the bar.
        val row = many.first {
            val at = runCatching { bounds("row ${it.id}") }.getOrNull() ?: return@first false
            at.bottom > fade.top + 8.dp && at.top < barTop() - 8.dp
        }
        compose.onNodeWithTag("row ${row.id}").performTouchInput {
            val visible = (barTop() - 4.dp - bounds("row ${row.id}").top).toPx()
            click(Offset(centerX, visible.coerceAtMost(height - 1f)))
        }
        compose.waitForIdle()
        assertEquals(listOf("copy ${row.id}"), fake.calls)
    }

    @Test
    fun the_fade_itself_takes_no_touches() {
        var taps = 0
        compose.setContent {
            TetherTheme(dark = true) {
                WithBottomBar(Tab.Home, {}) {
                    Box(Modifier.fillMaxSize()) {
                        Box(
                            Modifier.align(Alignment.BottomCenter).padding(bottom = 90.dp).fillMaxWidth()
                                .height(16.dp).testTag("under").clickable { taps++ },
                        )
                        BottomFade()
                    }
                }
            }
        }
        compose.onNodeWithTag("under").performTouchInput { click() }
        compose.waitForIdle()
        assertEquals(1, taps)
    }

    @Test
    fun the_row_of_actions_floats_clear_of_the_bar() {
        val fake = FakeClipboard(history = many)
        clipboard(fake)
        compose.insets(compose.activity, 48)
        compose.onNodeWithTag("row link").performTouchInput { longClick() }
        compose.waitForIdle()
        compose.onNodeWithTag("row meeting").performClick()
        compose.waitForIdle()
        val copy = compose.onNodeWithText("Copy 2 together").getUnclippedBoundsInRoot()
        assertTrue(copy.bottom < barTop())
        assertTrue("the fade is behind the whole row", bounds("bottom fade").top < copy.top - 12.dp)
        toTheEnd()
        assertTrue(bounds("row more20").bottom <= copy.top - 12.dp)
        compose.onNodeWithText("Copy 2 together").performClick()
        compose.waitForIdle()
        assertEquals(1, fake.calls.size)
    }

    @Test
    fun the_home_page_scrolls_its_last_button_clear() {
        show(Tab.Home) {
            HomeScreen(
                homeUi(LinkUi(Phase.Online, "Ali-PC", SampleState, SampleState)),
                HomeActions(), phoneName = "Galaxy S23 Ultra", scroll = ScrollState(100_000),
            )
        }
        for (navigation in listOf(24, 48)) {
            compose.insets(compose.activity, navigation)
            compose.onNodeWithText("Start timer").performScrollTo()
            compose.waitForIdle()
            assertEquals(screenBottom(), bounds("bottom fade").bottom)
        }
    }

    @Test
    fun keys_and_mouse_stay_above_the_bar() {
        show(Tab.Keys) { KeysScreen(KeysUi("Ali-PC", enabled = true), {}) }
        for (navigation in listOf(0, 24, 48)) {
            compose.insets(compose.activity, navigation)
            val keyboard = compose.onNodeWithText("Show keyboard").getUnclippedBoundsInRoot()
            assertTrue(keyboard.bottom < barTop())
            compose.onNodeWithTag("bottom fade").assertDoesNotExist()
        }
    }

    @Test
    fun with_the_keyboard_up_there_is_no_bar_and_the_page_ends_above_it() {
        val app = RuntimeEnvironment.getApplication() as TetherApp
        app.store.savePaired("""{"pc":"ab","name":"Ali-PC"}""")
        val fake = FakeClipboard(history = many)
        compose.setContent { TetherTheme(dark = true) { AppRoot(app, fake, FakeCheck(available = false)) } }
        compose.onNodeWithText("Clipboard").performClick()
        compose.insets(compose.activity, navigation = 24)
        val list = { compose.onNode(hasScrollToIndexAction()).getUnclippedBoundsInRoot() }
        assertEquals(screenBottom(), list().bottom)
        compose.insets(compose.activity, navigation = 24, keyboard = 300)
        compose.onNodeWithTag("bottom bar").assertDoesNotExist()
        compose.onNodeWithTag("bottom fade").assertDoesNotExist()
        assertEquals(screenBottom() - 300.dp, list().bottom)
    }
}
