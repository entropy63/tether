package app.tether.phone

import androidx.activity.ComponentActivity
import org.junit.Assert.assertFalse
import android.net.ConnectivityManager
import android.os.Looper
import android.view.ViewGroup
import org.robolectric.Shadows.shadowOf
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import app.tether.phone.input.PadSettings
import app.tether.phone.ui.keys.PadLayout
import app.tether.phone.ui.keys.uprightRoom
import androidx.compose.ui.unit.Density
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.runtime.Composer
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.CompositionTracer
import androidx.compose.runtime.InternalComposeTracingApi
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
    fun the_button_that_unlocks_the_clipboard_is_above_the_bar() {
        show(Tab.Clipboard) {
            ClipboardTab(
                FakeClipboard(), HistoryLock(), FakeCheck(true), lockHistory = true, dots = true,
                turnSyncOn = {}, setup = SetupActions(), now = { CLIP_NOW }, decodeOn = Dispatchers.Unconfined,
            )
        }
        for (navigation in listOf(0, 24, 48)) {
            compose.insets(compose.activity, navigation)
            val button = compose.onNodeWithText("Unlock").getUnclippedBoundsInRoot()
            assertTrue("$button", button.bottom < barTop())
        }
    }

    @Test
    fun the_home_page_scrolls_its_last_button_clear() {
        show(Tab.Home) {
            HomeScreen(
                homeUi(LinkUi(Phase.Online, "My-PC", SampleState, SampleState)),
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
        show(Tab.Keys) { KeysScreen(KeysUi("My-PC", enabled = true), {}) }
        for (navigation in listOf(0, 24, 48)) {
            compose.insets(compose.activity, navigation)
            val keyboard = compose.onNodeWithText("Show keyboard").getUnclippedBoundsInRoot()
            assertTrue(keyboard.bottom < barTop())
            compose.onNodeWithTag("bottom fade").assertDoesNotExist()
        }
    }

    private fun app(show: (@Composable () -> Unit) -> Unit = { compose.setContent(it) }) {
        val app = RuntimeEnvironment.getApplication() as TetherApp
        app.pairedWith()
        show { TetherTheme(dark = true) { AppRoot(app, FakeClipboard(history = many), FakeCheck(available = false)) } }
        compose.waitForIdle()
    }

    private fun arrange() {
        compose.onNodeWithText("Keys").performClick()
        compose.onNodeWithContentDescription("Touchpad settings").performClick()
        compose.onNodeWithText("Arrange buttons").performScrollTo().performClick()
        compose.waitForIdle()
    }

    private fun arranging(yes: Boolean) {
        if (yes) {
            compose.onNodeWithTag("bottom bar").assertDoesNotExist()
            compose.onNodeWithTag("touchpad").assertDoesNotExist()
            compose.onNodeWithText("Done").assertExists()
        } else {
            compose.onNodeWithText("Done").assertDoesNotExist()
            compose.onNodeWithTag("bottom bar").assertExists()
        }
    }

    @Test
    fun arranging_has_no_bar_and_back_or_done_bring_it_back() {
        app()
        arrange()
        arranging(true)
        compose.insets(compose.activity, navigation = 48)
        compose.onNodeWithText("Put everything back").performScrollTo()
        val last = compose.onNodeWithText("Put everything back").getUnclippedBoundsInRoot()
        assertTrue("$last", last.bottom <= screenBottom() - 48.dp)
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
        compose.onNodeWithText("Arrange buttons").assertExists()
        arranging(false)
        compose.onNodeWithText("Arrange buttons").performScrollTo().performClick()
        compose.waitForIdle()
        arranging(true)
        compose.onNodeWithText("Done").performClick()
        compose.waitForIdle()
        arranging(false)
    }

    /** Android ends the app in the background and restores it. */
    @Test
    fun arranging_goes_on_when_the_app_is_restored() {
        val restored = StateRestorationTester(compose)
        app(restored::setContent)
        arrange()
        compose.onNodeWithContentDescription("Hide Keyboard button").performClick()
        repeat(2) {
            restored.emulateSavedInstanceStateRestore()
            arranging(true)
            compose.onNodeWithContentDescription("Show Keyboard button").assertExists()
        }
    }

    /** The bar is away, so only something else can lead off the tab: here the pairing that goes. */
    @Test
    fun arranging_ends_when_the_tab_is_left() {
        app()
        arrange()
        val app = RuntimeEnvironment.getApplication() as TetherApp
        compose.runOnUiThread { app.removePc() }
        compose.waitUntil(5_000) { app.pcs.current.value == null }
        compose.waitForIdle()
        compose.onNodeWithText("Done").assertDoesNotExist()
        compose.runOnUiThread { app.pairsWith("ab") }
        compose.waitUntil(5_000) {
            shadowOf(Looper.getMainLooper()).idle()
            app.pcs.current.value != null
        }
        // With a network, this PC would be looked for.
        shadowOf(app.getSystemService(ConnectivityManager::class.java)).setActiveNetworkInfo(null)
        compose.runOnUiThread { app.repository.setVisible(true) }
        compose.waitUntil(5_000) {
            compose.onAllNodesWithTag("bottom bar").fetchSemanticsNodes().isNotEmpty()
        }
        arranging(false)
    }

    /** With what is round the page in the app, and Android's bars where [bars] puts them. */
    private fun room(bars: WindowInsetsCompat.Builder.((Int) -> Int) -> Unit): Pair<Float, Float> {
        var room = 0f
        compose.setContent {
            room = uprightRoom()
            val sides = WindowInsetsSides.Horizontal + WindowInsetsSides.Top
            Box(Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(sides))) {
                TetherTheme(dark = true) {
                    WithBottomBar(Tab.Keys, {}) {
                        KeysScreen(
                            KeysUi("My-PC", enabled = true, modifiers = true, screen = false), {},
                            settings = PadSettings(PadLayout(padHeight = 2_000)),
                        )
                    }
                }
            }
        }
        compose.waitForIdle()
        compose.runOnUiThread {
            val density = compose.activity.resources.displayMetrics.density
            val given = WindowInsetsCompat.Builder().apply { bars { (it * density).toInt() } }.build()
            val view = compose.activity.findViewById<ViewGroup>(android.R.id.content).getChildAt(0)
            ViewCompat.dispatchApplyWindowInsets(view, given)
        }
        compose.waitForIdle()
        val pad = bounds("touchpad")
        return PadLayout().most(room).toFloat() to (pad.bottom - pad.top).value
    }

    private fun upright(navigation: Int) {
        val (most, drawn) = room { px ->
            setInsets(WindowInsetsCompat.Type.statusBars(), Insets.of(0, px(36), 0, 0))
            setInsets(WindowInsetsCompat.Type.displayCutout(), Insets.of(0, px(34), 0, 0))
            setInsets(WindowInsetsCompat.Type.navigationBars(), Insets.of(0, 0, 0, px(navigation)))
        }
        assertEquals(drawn, most, 1.5f)
        assertEquals(824f - 36 - navigation - 148 - 246, most, 1.5f)
    }

    @Test
    fun the_area_can_be_made_as_high_as_the_page_draws_it() = upright(navigation = 24)

    @Test
    fun and_with_three_buttons_below() = upright(navigation = 48)

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun lying_down_it_knows_the_room_the_phone_has_upright() {
        // Android's three buttons on one side, the camera on the other.
        val (most) = room { px ->
            setInsets(WindowInsetsCompat.Type.statusBars(), Insets.of(0, px(24), 0, 0))
            setInsets(WindowInsetsCompat.Type.displayCutout(), Insets.of(px(36), 0, 0, 0))
            setInsets(WindowInsetsCompat.Type.navigationBars(), Insets.of(0, 0, px(48), 0))
        }
        assertEquals(824f - 36 - 48 - 148 - 246, most, 1.5f)
    }

    @Test
    fun with_the_keyboard_up_there_is_no_bar_and_the_page_ends_above_it() {
        val app = RuntimeEnvironment.getApplication() as TetherApp
        app.pairedWith()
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

    @OptIn(InternalComposeTracingApi::class)
    @Test
    fun while_the_keyboard_slides_nothing_is_composed() {
        val app = RuntimeEnvironment.getApplication() as TetherApp
        app.pairedWith()
        compose.setContent { TetherTheme(dark = true) { AppRoot(app, FakeClipboard(history = many), FakeCheck(available = false)) } }
        for (page in listOf("Keys", "Clipboard")) {
            compose.onNodeWithTag("bottom bar").assertExists()
            compose.onNodeWithText(page).performClick()
            compose.insets(compose.activity, navigation = 24)
            val composed = mutableListOf<String>()
            Composer.setTracer(object : CompositionTracer {
                override fun isTraceInProgress() = true
                override fun traceEventEnd() = Unit
                override fun traceEventStart(key: Int, dirty1: Int, dirty2: Int, info: String) { composed += info }
            })
            try {
                // It begins with one change, and closing ends with one.
                compose.slide(compose.activity, 0, 300, navigation = 24) { if (it <= 30) composed.clear() }
                assertEquals(page, emptyList<String>(), composed.distinct())
                var last = 0
                compose.slide(compose.activity, 300, 0, navigation = 24) { if (it > 0) last = composed.size }
                assertEquals("$page: $composed", 0, last)
            } finally {
                Composer.setTracer(null)
            }
        }
    }
}
