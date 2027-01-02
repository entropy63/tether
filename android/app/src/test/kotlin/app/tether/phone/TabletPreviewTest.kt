package app.tether.phone

import android.content.res.Configuration
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.view.inspector.WindowInspector
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.DpRect
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import androidx.compose.ui.unit.width
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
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
import app.tether.phone.ui.LocalRoom
import app.tether.phone.ui.Room
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.keys.KeysTab
import app.tether.phone.ui.screen.ScreenTools
import app.tether.phone.ui.theme.TetherTheme
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue

/** The page "Keys" on a tablet of 1752 by 2800 pixels, at the densities Samsung lets one choose. */
@RunWith(RobolectricTestRunner::class)
class TabletPreviewTest {
    @get:Rule val compose = createComposeRule()

    /** A PC whose picture stands still; it counts the viewings. */
    private class Port : ScreenPort {
        val asked = CopyOnWriteArrayList<String>()
        val cuts = CopyOnWriteArrayList<Long>()
        private val queues = CopyOnWriteArrayList<LinkedBlockingQueue<ByteArray>>()
        override fun open(ask: String): ScreenOpened {
            asked += ask
            queues += LinkedBlockingQueue<ByteArray>().apply { put(byteArrayOf(3, 0)) }
            val screens = listOf(PcScreen(0, "Screen 1", true, 0, 0, 1920, 1080))
            return ScreenOpened.Ok(queues.size.toLong(), ScreenInfo(screens, 0, 1280, 720))
        }
        override fun next(handle: Long): ByteArray = queues[handle.toInt() - 1].take()
        override fun wantKey(handle: Long) = Unit
        override fun cut(handle: Long) {
            cuts += handle
            queues[handle.toInt() - 1].put(ByteArray(0))
        }
    }

    private object NoInput : InputPort {
        override fun open(): Answer<Long> = Answer.Ok(1)
        override fun send(handle: Long, events: String): Answer<Blocked?> = Answer.Ok(null)
        override fun close(handle: Long) = Unit
    }

    private val port = Port()
    private var link by mutableStateOf(LinkUi(Phase.Online, "My-PC", SampleState.copy(input = true, screen = true)))
    /** The tablet as it is turned now, `null`: as the test began. */
    private var turned by mutableStateOf<Int?>(null)

    /** The app, as it is seen or not. */
    private val app = object : LifecycleOwner {
        val now = LifecycleRegistry(this)
        override val lifecycle get() = now
    }

    private fun show() {
        compose.runOnUiThread { app.now.currentState = Lifecycle.State.RESUMED }
        val tools = ScreenTools(ScreenPrefs(RuntimeEnvironment.getApplication()), { false }) { decoder, ask ->
            ScreenSession(port, decoder, ask, CoroutineScope(Dispatchers.Default), Dispatchers.IO)
        }
        tools.prefs.on = true
        compose.setContent {
            val now = LocalConfiguration.current
            val turn = turned
            val config = if (turn == null) now else Configuration(now).apply {
                orientation = turn
                val (long, short) = maxOf(now.screenWidthDp, now.screenHeightDp) to minOf(now.screenWidthDp, now.screenHeightDp)
                val wide = turn == Configuration.ORIENTATION_LANDSCAPE
                screenWidthDp = if (wide) long else short
                screenHeightDp = if (wide) short else long
            }
            val size = if (turn == null) Modifier else Modifier.requiredSize(config.screenWidthDp.dp, config.screenHeightDp.dp)
            val room = Room.of(DpSize(config.screenWidthDp.dp, config.screenHeightDp.dp))
            CompositionLocalProvider(LocalConfiguration provides config, LocalRoom provides room, LocalLifecycleOwner provides app) {
                TetherTheme(dark = true) {
                    Box(size) {
                        WithBottomBar(Tab.Keys, {}) {
                            KeysTab(link, { InputSession(NoInput, CoroutineScope(Dispatchers.Unconfined), Dispatchers.Unconfined) { 0L } }, {}, screen = tools)
                        }
                    }
                }
            }
        }
        pictureComes()
    }

    private fun pictureComes() {
        compose.waitUntil(10_000) {
            compose.onNodeWithContentDescription("Full screen").runCatching { assertExists() }.isSuccess
        }
        compose.waitForIdle()
    }

    private fun surfaces(): List<SurfaceView> {
        fun find(view: View): List<SurfaceView> = if (view is SurfaceView) listOf(view)
        else (view as? ViewGroup)?.let { group -> (0 until group.childCount).flatMap { find(group.getChildAt(it)) } }.orEmpty()
        return WindowInspector.getGlobalWindowViews().flatMap(::find)
    }

    private fun box(tag: String): DpRect = compose.onNodeWithTag(tag).getUnclippedBoundsInRoot()

    /** The small picture, then full screen and back: always one surface that has a size, and one viewing. */
    private fun works() {
        show()
        val small = surfaces().single()
        assertTrue("${small.width} x ${small.height}", small.width > 300 && small.height > 150)
        assertEquals(16f / 9f, small.width.toFloat() / small.height, 0.03f)
        assertTrue(box("touchpad").height >= 56.dp)
        assertTrue(box("preview").bottom <= box("touchpad").top)

        compose.onNodeWithContentDescription("Full screen").performClick()
        compose.waitForIdle()
        val full = surfaces().single()
        val screen = RuntimeEnvironment.getApplication().resources.displayMetrics
        assertEquals(screen.widthPixels.toFloat(), full.width.toFloat(), 2f)
        assertEquals(16f / 9f, full.width.toFloat() / full.height, 0.03f)

        compose.onNodeWithContentDescription("Options").performClick()
        compose.onNodeWithText("Exit full screen").performClick()
        compose.mainClock.advanceTimeBy(2_000)
        compose.waitForIdle()
        assertEquals(small.width, surfaces().single().width)
        assertEquals(1, port.asked.size)
        assertTrue(port.cuts.isEmpty())
    }

    @Test @Config(qualifiers = "w1001dp-h1600dp-port-280dpi") fun upright_280() = works()
    @Test @Config(qualifiers = "w876dp-h1400dp-port-320dpi") fun upright_320() = works()
    @Test @Config(qualifiers = "w778dp-h1244dp-port-360dpi") fun upright_360() = works()
    @Test @Config(qualifiers = "w1600dp-h1001dp-land-280dpi") fun lying_280() = works()
    @Test @Config(qualifiers = "w1400dp-h876dp-land-320dpi") fun lying_320() = works()
    @Test @Config(qualifiers = "w1244dp-h778dp-land-360dpi") fun lying_360() = works()

    @Test
    @Config(qualifiers = "w1400dp-h1400dp-land-320dpi")
    fun turning_it_does_not_start_the_picture_again() {
        show()
        for (way in List(3) { listOf(Configuration.ORIENTATION_PORTRAIT, Configuration.ORIENTATION_LANDSCAPE) }.flatten()) {
            turned = way
            compose.waitForIdle()
            assertTrue(surfaces().single().height > 150)
        }
        assertEquals(1, port.asked.size)
        assertTrue(port.cuts.isEmpty())
    }

    /** As MainActivity and the link do it: the page starts, and in the same moment the link looks for the PC anew. */
    @Test
    @Config(qualifiers = "w876dp-h1400dp-port-320dpi")
    fun back_in_the_app_one_viewing_begins_and_not_one_that_is_closed_at_once() {
        show()
        val online = link
        for (times in 1..3) {
            compose.runOnUiThread { app.now.currentState = Lifecycle.State.CREATED }
            compose.waitForIdle()
            assertEquals(times, port.cuts.size)
            compose.runOnUiThread {
                app.now.currentState = Lifecycle.State.RESUMED
                link = LinkUi(Phase.Connecting, "My-PC", lastState = online.state)
            }
            compose.waitForIdle()
            compose.runOnUiThread { link = online }
            pictureComes()
            assertEquals(times + 1, port.asked.size)
        }
    }

    @Test
    @Config(qualifiers = "w1400dp-h876dp-land-320dpi")
    fun lying_down_the_rows_are_beside_the_area_and_the_picture_is_no_stamp() {
        show()
        assertTrue(box("preview").toString(), box("preview").width >= 600.dp)
        assertTrue(box("touchpad").toString(), box("touchpad").height >= 200.dp)
        val esc = compose.onNodeWithText("Esc").getUnclippedBoundsInRoot()
        assertTrue(esc.left >= box("touchpad").right)
    }

    @Test
    @Config(qualifiers = "w915dp-h412dp-land-xhdpi")
    fun a_phone_lying_down_still_has_no_room_for_it() {
        val tools = ScreenTools(ScreenPrefs(RuntimeEnvironment.getApplication()), { false }) { decoder, ask ->
            ScreenSession(port, decoder, ask, CoroutineScope(Dispatchers.Unconfined), Dispatchers.Unconfined)
        }
        tools.prefs.on = true
        compose.setContent {
            TetherTheme(dark = true) {
                KeysTab(link, { InputSession(NoInput, CoroutineScope(Dispatchers.Unconfined), Dispatchers.Unconfined) { 0L } }, {}, screen = tools)
            }
        }
        compose.waitForIdle()
        assertTrue(surfaces().isEmpty())
        assertTrue(port.asked.isEmpty())
    }
}
