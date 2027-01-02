package app.tether.phone

import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.view.inspector.WindowInspector
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import app.tether.phone.input.InputPort
import app.tether.phone.input.InputSession
import app.tether.phone.link.Answer
import app.tether.phone.link.Blocked
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Phase
import app.tether.phone.screen.PcScreen
import app.tether.phone.screen.ScreenInfo
import app.tether.phone.screen.ScreenOpened
import app.tether.phone.screen.ScreenPort
import app.tether.phone.screen.ScreenPrefs
import app.tether.phone.screen.ScreenSession
import app.tether.phone.ui.AppRoot
import app.tether.phone.ui.LocalBottomCover
import app.tether.phone.ui.LocalRoom
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.keys.KeysTab
import app.tether.phone.ui.rememberRoom
import app.tether.phone.ui.screen.ScreenTools
import app.tether.phone.ui.theme.TetherTheme
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

private const val LYING = "w1318dp-h824dp-land-xhdpi"
private const val UPRIGHT = "w824dp-h1318dp-port-xhdpi"
/** Beside another app. */
private const val HALF = "w654dp-h824dp-port-xhdpi"

/** The app's own activity is turned, and put beside another app: nothing of it is built anew. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = LYING)
class TurningTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()

    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private val asked = CopyOnWriteArrayList<String>()
    private val cuts = CopyOnWriteArrayList<Long>()
    private val sent = CopyOnWriteArrayList<String>()
    private var made = 0
    private var cover = 0.dp

    private fun show(content: @Composable () -> Unit) {
        compose.runOnUiThread { compose.activity.setContent { TetherTheme(dark = true, content = content) } }
        compose.waitForIdle()
    }

    private fun size(qualifiers: String) {
        val activity = compose.activity
        RuntimeEnvironment.setQualifiers(qualifiers)
        compose.waitForIdle()
        assertSame(activity, compose.activity)
    }

    private fun there(tag: String) = runCatching { compose.onNodeWithTag(tag).assertExists() }.isSuccess
    private fun tab(tab: Tab) = compose.onNode(hasText(tab.label) and isSelectable())

    @Test
    fun the_bar_goes_from_the_side_to_the_end_and_the_page_is_the_same_one() {
        show {
            CompositionLocalProvider(LocalRoom provides rememberRoom()) {
                WithBottomBar(Tab.Keys, {}) {
                    val _ = remember { ++made }
                    cover = LocalBottomCover.current
                    Box(Modifier.fillMaxSize().testTag("page"))
                }
            }
        }
        for (way in listOf(UPRIGHT, LYING, HALF, LYING)) {
            size(way)
            compose.mainClock.advanceTimeBy(200)
            compose.waitForIdle()
            assertEquals(way, way == LYING, there("side bar"))
            assertEquals(way, way != LYING, there("bottom bar"))
            assertEquals(way, if (way == LYING) 92f else 0f, compose.onNodeWithTag("page").getUnclippedBoundsInRoot().left.value, 0.5f)
            assertEquals(way, way != LYING, cover > 0.dp)
        }
        assertEquals(1, made)
    }

    /** Opened, a device that folds has another screen, and that can have another density. */
    @Test
    @Config(qualifiers = "w360dp-h800dp-port-xhdpi")
    fun unfolded_it_is_the_same_app_with_its_tabs_at_the_side() {
        show { CompositionLocalProvider(LocalRoom provides rememberRoom()) { WithBottomBar(Tab.Keys, {}) { val _ = remember { ++made } } } }
        assertTrue(there("bottom bar"))
        size("w840dp-h700dp-land-hdpi")
        compose.mainClock.advanceTimeBy(200)
        compose.waitForIdle()
        assertTrue(there("side bar"))
        assertEquals(1, made)
    }

    /** Pulled to half of the screen, the arrangement waits for the hand to rest. */
    @Test
    fun beside_another_app_it_changes_only_when_the_size_rests() {
        show { CompositionLocalProvider(LocalRoom provides rememberRoom()) { WithBottomBar(Tab.Keys, {}) {} } }
        compose.mainClock.autoAdvance = false
        for (wide in listOf(1100, 900, 700, 654)) {
            RuntimeEnvironment.setQualifiers("w${wide}dp-h824dp-${if (wide > 824) "land" else "port"}-xhdpi")
            compose.mainClock.advanceTimeBy(80)
            assertTrue("$wide", there("side bar"))
        }
        compose.mainClock.advanceTimeBy(200)
        assertTrue(there("bottom bar"))
        assertFalse(there("side bar"))
    }

    @Test
    fun the_tab_the_place_in_the_list_and_what_is_open_stay() {
        app.pairedWith()
        val many = (1..60).map { clip("more$it", "Note $it", ago = 3_000L + it) }
        val clipboard = FakeClipboard(history = many)
        show { AppRoot(app, clipboard, FakeCheck(available = false)) }
        tab(Tab.Clipboard).performClick()
        compose.waitForIdle()
        val list = compose.onNode(hasScrollToIndexAction())
        list.performScrollToIndex(30)
        compose.waitForIdle()
        for (way in listOf(UPRIGHT, HALF, LYING)) {
            size(way)
            compose.mainClock.advanceTimeBy(200)
            compose.waitForIdle()
            tab(Tab.Clipboard).assertIsSelected()
            compose.onNodeWithTag("row more31").assertIsDisplayed()
        }
        tab(Tab.Keys).performClick()
        compose.onNodeWithContentDescription("Touchpad settings").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Arrange buttons").assertExists()
        size(UPRIGHT)
        compose.onNodeWithText("Arrange buttons").assertExists()
    }

    private val screen = object : ScreenPort {
        private val queues = CopyOnWriteArrayList<LinkedBlockingQueue<ByteArray>>()
        override fun open(ask: String): ScreenOpened {
            asked += ask
            queues += LinkedBlockingQueue<ByteArray>().apply { put(byteArrayOf(3, 0)) }
            return ScreenOpened.Ok(queues.size.toLong(), ScreenInfo(listOf(PcScreen(0, "Screen 1", true, 0, 0, 1920, 1080)), 0, 1280, 720))
        }
        override fun next(handle: Long): ByteArray = queues[handle.toInt() - 1].take()
        override fun wantKey(handle: Long) = Unit
        override fun cut(handle: Long) {
            cuts += handle
            queues[handle.toInt() - 1].put(ByteArray(0))
        }
    }

    private val keys = object : InputPort {
        override fun open(): Answer<Long> = Answer.Ok(1)
        override fun send(handle: Long, events: String): Answer<Blocked?> {
            sent += events
            return Answer.Ok(null)
        }
        override fun close(handle: Long) = Unit
    }

    private fun keys(preview: Boolean) {
        val tools = ScreenTools(ScreenPrefs(app), { false }) { decoder, ask ->
            ScreenSession(screen, decoder, ask, CoroutineScope(Dispatchers.Default), Dispatchers.IO)
        }
        tools.prefs.on = preview
        val link = LinkUi(Phase.Online, "My-PC", SampleState.copy(input = true, modifiers = true, screen = true))
        show {
            CompositionLocalProvider(LocalRoom provides rememberRoom()) {
                WithBottomBar(Tab.Keys, {}) {
                    KeysTab(
                        link, { InputSession(keys, CoroutineScope(Dispatchers.Unconfined), Dispatchers.Unconfined) { 0L } }, {},
                        screen = tools,
                    )
                }
            }
        }
    }

    private fun surfaces(): List<SurfaceView> {
        fun find(view: View): List<SurfaceView> = if (view is SurfaceView) listOf(view)
        else (view as? ViewGroup)?.let { group -> (0 until group.childCount).flatMap { find(group.getChildAt(it)) } }.orEmpty()
        return WindowInspector.getGlobalWindowViews().flatMap(::find)
    }

    @Test
    fun the_preview_keeps_its_one_session() {
        keys(preview = true)
        compose.waitUntil(10_000) { runCatching { compose.onNodeWithContentDescription("Full screen").assertExists() }.isSuccess }
        for (way in listOf(UPRIGHT, LYING, HALF, UPRIGHT)) {
            size(way)
            compose.mainClock.advanceTimeBy(200)
            compose.waitForIdle()
            assertTrue(way, surfaces().single().height > 150)
        }
        assertEquals(1, asked.size)
        assertTrue(cuts.isEmpty())
    }

    @Test
    fun what_is_held_is_let_go() {
        keys(preview = false)
        compose.onNodeWithText("Left click").performTouchInput { down(center) }
        compose.waitForIdle()
        assertTrue("$sent", "\"down\":true" in sent.joinToString(""))
        sent.clear()
        size(UPRIGHT)
        assertTrue("$sent", "\"down\":false" in sent.joinToString(""))
        // And only then: nothing is sent for a page that is as it was.
        sent.clear()
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        assertTrue("$sent", sent.isEmpty())
    }
}
