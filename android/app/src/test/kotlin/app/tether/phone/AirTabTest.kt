package app.tether.phone

import android.content.Context
import android.content.pm.ActivityInfo
import android.hardware.Sensor
import android.hardware.SensorManager
import android.hardware.display.DisplayManager
import android.os.Looper
import android.os.SystemClock
import android.view.Display
import android.view.InputDevice
import android.view.KeyEvent
import android.view.Surface
import android.view.View
import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.WindowInfo
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertHasClickAction
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.lifecycle.Lifecycle
import app.tether.phone.input.AirClick
import app.tether.phone.input.AirMove
import app.tether.phone.input.AirPrefs
import app.tether.phone.input.AirSettings
import app.tether.phone.input.AirTools
import app.tether.phone.input.Calls
import app.tether.phone.input.InputPort
import app.tether.phone.input.InputSession
import app.tether.phone.input.PadSettings
import app.tether.phone.input.TouchpadPrefs
import app.tether.phone.link.Answer
import app.tether.phone.link.Blocked
import app.tether.phone.link.LinkCode
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcRepository
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.screen.PcScreen
import app.tether.phone.screen.ScreenInfo
import app.tether.phone.screen.ScreenOpened
import app.tether.phone.screen.ScreenPort
import app.tether.phone.screen.ScreenPrefs
import app.tether.phone.screen.ScreenSession
import app.tether.phone.ui.AppRoot
import app.tether.phone.ui.keys.KeysTab
import app.tether.phone.ui.screen.ScreenTools
import app.tether.phone.ui.screenDirection
import app.tether.phone.ui.theme.TetherTheme
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadow.api.Shadow
import org.robolectric.shadows.SensorBuilder
import org.robolectric.shadows.ShadowInputEvent
import org.robolectric.shadows.ShadowDisplayManager

/** A phone that can be rung. */
private class FakeCalls : Calls {
    override var now = false
    var began: (() -> Unit)? = null
    override fun watch(began: () -> Unit): () -> Unit {
        this.began = began
        return { this.began = null }
    }

    fun ring() {
        now = true
        began?.invoke()
    }
}

/** What reached the pretend PC, and what it answers. */
private class AirPc : InputPort {
    val messages = CopyOnWriteArrayList<String>()
    var blocked: Blocked? = null
    var gone = false
    override fun open(): Answer<Long> = if (gone) Answer.Error(LinkCode.Unreachable) else Answer.Ok(1)
    override fun send(handle: Long, events: String): Answer<Blocked?> {
        messages += events
        return if (gone) Answer.Error(LinkCode.Unreachable) else Answer.Ok(blocked)
    }
    override fun close(handle: Long) = Unit

    /** Everything since the last time. */
    fun all() = messages.joinToString("").also { messages.clear() }
}

/** A PC whose picture stands still until the viewing ends. */
private class StillScreen : ScreenPort {
    private val packets = LinkedBlockingQueue<ByteArray>(listOf(byteArrayOf(3, 0)))
    override fun open(ask: String): ScreenOpened =
        ScreenOpened.Ok(1, ScreenInfo(listOf(PcScreen(0, "Screen 1", true)), 0, 1280, 720))
    override fun next(handle: Long): ByteArray = packets.take()
    override fun wantKey(handle: Long) = Unit
    override fun cut(handle: Long) { packets += ByteArray(0) }
}

private const val LEFT_DOWN = """{"do":"button","button":"left","down":true}"""
private const val LEFT_UP = """{"do":"button","button":"left","down":false}"""
private const val RIGHT_DOWN = """{"do":"button","button":"right","down":true}"""
private const val RIGHT_UP = """{"do":"button","button":"right","down":false}"""

/** The air mouse on its page, in the app's own activity: what starts it, and all that stops it. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-port-xhdpi")
class AirTabTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()

    private val app get() = RuntimeEnvironment.getApplication()
    private val new = SampleState.copy(input = true, modifiers = true, middle = true, smooth = true, screen = true)
    private fun online(state: PcState = new) = LinkUi(Phase.Online, "My-PC", state)

    private val motion = FakeMotion()
    private val calls = FakeCalls()
    private val pc = AirPc()
    private var link by mutableStateOf(online())
    private var here by mutableStateOf(true)
    private var airDirection by mutableStateOf<Int?>(ActivityInfo.SCREEN_ORIENTATION_PORTRAIT)
    private var on
        get() = airDirection != null
        set(value) { airDirection = if (value) compose.activity.window.decorView.screenDirection() else null }
    private var arranging by mutableStateOf(false)
    private var focused by mutableStateOf(true)
    private var tools: ScreenTools? = null
    private var visits = 0

    private fun show(settings: AirSettings = AirSettings(), motion: FakeMotion = this.motion) {
        AirPrefs(app).save(settings)
        val scope = CoroutineScope(Dispatchers.Unconfined)
        val phone = AirTools(motion, calls)
        // Opened anew, as after another tab.
        val visit = ++visits
        compose.runOnUiThread {
            compose.activity.setContent {
                TetherTheme(dark = true) {
                    val window = object : WindowInfo by LocalWindowInfo.current {
                        override val isWindowFocused get() = focused
                    }
                    if (here) key(visit) {
                        CompositionLocalProvider(LocalWindowInfo provides window) { KeysTab(
                            link, { InputSession(pc, scope, Dispatchers.Unconfined) { SystemClock.uptimeMillis() } }, {},
                            screen = tools, airDirection = airDirection, switchAir = { airDirection = it }, airTools = phone,
                            arranging = arranging, arrange = { arranging = it },
                        ) }
                    }
                }
            }
        }
        compose.waitForIdle()
        pc.all()
    }

    private fun circle() = compose.onNodeWithTag("air circle")

    /** In the root, whose coordinates stay when the page changes under the finger. */
    private fun middle() = circle().fetchSemanticsNode().boundsInRoot.center

    private fun press() {
        val at = middle()
        compose.onRoot().performTouchInput { down(at) }
        compose.waitForIdle()
    }

    private fun lift() {
        compose.onRoot().performTouchInput { up() }
        compose.waitForIdle()
    }

    /** What the PC hears while the phone turns to the right for as long as this. */
    private fun turn(millis: Long = 200): String {
        SystemClock.sleep(100)
        pc.all()
        compose.runOnUiThread { motion.turn(millis) }
        compose.waitForIdle()
        return pc.all()
    }

    private fun moving() = motion.listening.also { assertEquals(it, circleSays("Moving")) }
    private fun circleSays(state: String) = runCatching {
        circle().fetchSemanticsNode().config.getOrNull(SemanticsProperties.StateDescription) == state
    }.getOrDefault(false)

    /** Started by whichever way is chosen. */
    private fun start(move: AirMove) {
        press()
        if (move == AirMove.Toggle) lift()
        assertTrue("$move started", moving())
        assertTrue("\"move\"" in turn())
    }

    private fun press(code: Int, down: Boolean, repeat: Int = 0, device: InputDevice? = null) {
        val now = SystemClock.uptimeMillis()
        val event = KeyEvent(now, now, if (down) KeyEvent.ACTION_DOWN else KeyEvent.ACTION_UP, code, repeat)
        Shadow.extract<ShadowInputEvent>(event).setDevice(device)
        compose.runOnUiThread { passed = !compose.activity.dispatchKeyEvent(event) }
        compose.waitForIdle()
    }

    // The button and the circle.

    @Test
    fun a_phone_without_a_gyroscope_shows_nothing_of_it() {
        show(motion = FakeMotion(there = false))
        compose.onNodeWithContentDescription("Air mouse").assertDoesNotExist()
        circle().assertDoesNotExist()
        compose.onNodeWithText("Drag to move.\nTap to click.").assertExists()
    }

    @Test
    fun the_button_brings_the_circle_and_takes_it_away() {
        on = false
        show()
        circle().assertDoesNotExist()
        compose.onNodeWithText("Drag to move.\nTap to click.").assertExists()
        compose.onNodeWithContentDescription("Air mouse").assertIsOff().performClick()
        compose.waitForIdle()
        circle().assertExists()
        compose.onNodeWithText("Hold and move\nthe phone", useUnmergedTree = true).assertExists()
        compose.onNodeWithText("Tap to click", useUnmergedTree = true).assertExists()
        compose.onNodeWithText("Drag to move.\nTap to click.").assertDoesNotExist()
        compose.onNodeWithContentDescription("Air mouse").assertIsOn().performClick()
        compose.waitForIdle()
        circle().assertDoesNotExist()
        assertEquals("only looking at it starts nothing", 0, motion.starts)
    }

    @Test
    fun holding_moves_and_letting_go_stops() {
        show()
        assertEquals("", turn())
        press()
        compose.onNodeWithText("Moving", useUnmergedTree = true).assertExists()
        compose.onNodeWithText("Let go to stop", useUnmergedTree = true).assertExists()
        assertTrue(moving())
        val heard = turn()
        assertTrue(heard, "\"dx\":" in heard && "\"dx\":-" !in heard)
        // As the touchpad does it: only with a smooth pointer.
        assertFalse(heard, "\"over\"" in heard)
        lift()
        assertFalse(moving())
        assertEquals("", turn())
        assertEquals("not a tap", "", pc.all())
    }

    @Test
    fun a_tap_on_the_circle_clicks_and_two_fingers_click_right() {
        show()
        circle().performTouchInput { click() }
        compose.waitForIdle()
        assertTrue("""{"do":"click","button":"left"}""" in pc.all())
        val at = middle()
        compose.onRoot().performTouchInput {
            down(0, at)
            down(1, at + Offset(60f, 0f))
            up(0)
            up(1)
        }
        compose.waitForIdle()
        val heard = pc.all()
        assertTrue(heard, """{"do":"click","button":"right"}""" in heard && "left" !in heard)
        assertFalse(moving())
    }

    @Test
    fun toggle_says_and_does_what_is_drawn() {
        show(AirSettings(AirMove.Toggle))
        compose.onNodeWithText("Tap to start", useUnmergedTree = true).assertExists()
        circle().performTouchInput { click() }
        compose.waitForIdle()
        assertTrue(moving())
        compose.onNodeWithText("Tap to stop", useUnmergedTree = true).assertExists()
        assertTrue("\"move\"" in turn())
        // Beside the circle.
        compose.onNodeWithTag("touchpad").performTouchInput { click(Offset(40f, 40f)) }
        compose.mainClock.advanceTimeBy(500)
        compose.waitForIdle()
        assertTrue("""{"do":"click","button":"left"}""" in pc.all())
        assertTrue(moving())
        circle().performTouchInput { click() }
        compose.waitForIdle()
        assertFalse(moving())
    }

    @Test
    fun put_down_for_two_minutes_the_circle_rests_and_a_tap_starts_it_again() {
        show(AirSettings(AirMove.Toggle))
        start(AirMove.Toggle)
        turn()
        SystemClock.sleep(121_000)
        compose.runOnUiThread { motion.rest() }
        compose.waitForIdle()
        assertFalse(moving())
        assertFalse(staysOn())
        compose.onNodeWithText("Tap to start", useUnmergedTree = true).assertExists()
        compose.onNodeWithContentDescription("Air mouse").assertIsOn()
        start(AirMove.Toggle)
        assertTrue(moving())
        assertTrue("\"move\"" in turn())
    }

    @Test
    fun how_long_a_move_took_is_said_as_for_a_finger() {
        TouchpadPrefs(app).save(PadSettings(smooth = true))
        show()
        press()
        assertTrue("\"over\":" in turn())
        link = online(new.copy(smooth = false))
        compose.waitForIdle()
        val old = turn()
        assertTrue(old, "\"move\"" in old && "\"over\"" !in old)
        lift()
    }

    @Test
    fun a_second_finger_works_the_buttons_of_the_page() {
        show()
        press()
        val left = compose.onNodeWithText("Left click").fetchSemanticsNode().boundsInRoot.center
        compose.onRoot().performTouchInput { down(1, left) }
        compose.waitForIdle()
        assertTrue(LEFT_DOWN in pc.all())
        assertTrue("dragging", "\"move\"" in turn())
        compose.onRoot().performTouchInput { up(1) }
        compose.waitForIdle()
        assertTrue(LEFT_UP in pc.all())
        assertTrue(moving())
        lift()
    }

    // It stops.

    private fun stops(what: String, by: () -> Unit) {
        for (move in AirMove.entries) {
            here = true
            on = true
            arranging = false
            focused = true
            link = online()
            pc.blocked = null
            pc.gone = false
            calls.now = false
            compose.waitForIdle()
            show(AirSettings(move, AirClick.Volume))
            start(move)
            press(KeyEvent.KEYCODE_VOLUME_UP, down = true)
            assertTrue(LEFT_DOWN in pc.all())
            by()
            compose.waitForIdle()
            assertFalse("$what, $move: the sensor", motion.listening)
            if (!pc.gone) assertTrue("$what, $move: the button", LEFT_UP in pc.all())
            if (move == AirMove.Hold) lift()
            press(KeyEvent.KEYCODE_VOLUME_UP, down = false)
            assertFalse("$what, $move", "\"move\"" in turn())
            assertFalse("$what, $move", motion.listening)
        }
    }

    @Test
    fun it_stops_when_the_page_is_left() = stops("page left") { here = false }

    @Test
    fun it_stops_when_the_rows_are_arranged() = stops("arranging") { arranging = true }

    /** The notifications are pulled down over it. */
    @Test
    fun it_stops_when_something_covers_the_app() = stops("covered") { focused = false }

    @Test
    fun it_stops_when_it_is_switched_off() = stops("switched off") {
        compose.runOnUiThread { on = false }
    }

    @Test
    fun it_stops_when_a_call_comes() = stops("a call") {
        compose.runOnUiThread { calls.ring() }
        compose.waitForIdle()
        assertTrue(circleSays("Not moving"))
    }

    @Test
    fun it_stops_when_the_pc_is_lost() = stops("PC lost") {
        link = LinkUi(Phase.Off, "My-PC", null)
        compose.waitForIdle()
        circle().assertIsNotEnabled()
    }

    @Test
    fun it_stops_when_a_message_does_not_get_there() = stops("message lost") {
        pc.gone = true
        // Not while it is quiet after the button.
        SystemClock.sleep(100)
        compose.runOnUiThread { motion.turn(200) }
    }

    @Test
    fun it_stops_when_the_pc_no_longer_lets_the_phone_in() = stops("not allowed") {
        link = online(new.copy(input = false))
    }

    @Test
    fun it_stops_when_windows_refuses() = stops("refused") {
        pc.blocked = Blocked.LockScreen
        // Not while it is quiet after the button.
        SystemClock.sleep(100)
        compose.runOnUiThread { motion.turn(200) }
    }

    /** Also what a dark screen and a call over the whole screen do. */
    @Test
    fun it_stops_when_the_app_is_left() = stops("app left") {
        compose.activityRule.scenario.moveToState(Lifecycle.State.STARTED)
        assertFalse(motion.listening)
        compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
    }

    private fun withPreview() {
        ScreenPrefs(app).on = true
        tools = ScreenTools(ScreenPrefs(app), { false }) { decoder, ask ->
            ScreenSession(StillScreen(), decoder, ask, CoroutineScope(Dispatchers.Unconfined), Dispatchers.IO)
        }
    }

    @Test
    fun it_stops_when_the_preview_covers_the_phone() {
        withPreview()
        show(AirSettings(AirMove.Toggle, AirClick.Volume))
        compose.waitUntil(10_000) {
            compose.onAllNodesWithContentDescription("Full screen").fetchSemanticsNodes().isNotEmpty()
        }
        start(AirMove.Toggle)
        compose.onNodeWithContentDescription("Full screen").performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("full").assertExists()
        assertFalse(motion.listening)
        pc.all()
        press(KeyEvent.KEYCODE_VOLUME_UP, down = true)
        assertFalse(LEFT_DOWN in pc.all())
    }

    @Test
    fun turning_the_phone_does_not_stop_it() {
        show(AirSettings(AirMove.Toggle))
        start(AirMove.Toggle)
        val activity = compose.activity
        for (way in listOf("w915dp-h412dp-land-xhdpi", "w412dp-h915dp-port-xhdpi")) {
            val before = motion.screenTurns
            RuntimeEnvironment.setQualifiers(way)
            compose.waitForIdle()
            assertTrue(activity === compose.activity)
            assertTrue(way, moving())
            assertEquals("told of its new axes", before + 1, motion.screenTurns)
            assertTrue("\"move\"" in turn())
        }
        assertEquals("never stopped", 1, motion.starts)
    }

    /** From one side to the other: still lying down, but every axis is the other way round. */
    @Test
    @Config(qualifiers = "w915dp-h412dp-land-xhdpi")
    fun turning_it_upside_down_is_noticed() {
        show(AirSettings(AirMove.Toggle))
        start(AirMove.Toggle)
        val before = motion.screenTurns
        val display = app.getSystemService(DisplayManager::class.java).getDisplay(Display.DEFAULT_DISPLAY)
        shadowOf(display).setRotation(if (display.rotation == Surface.ROTATION_90) Surface.ROTATION_270 else Surface.ROTATION_90)
        ShadowDisplayManager.changeDisplay(display.displayId, "")
        shadowOf(Looper.getMainLooper()).idle()
        compose.waitForIdle()
        assertTrue("told of its new axes", motion.screenTurns > before)
        assertTrue(moving())
    }

    @Test
    fun a_finger_that_holds_goes_on_when_the_phone_is_turned() {
        show()
        press()
        RuntimeEnvironment.setQualifiers("w915dp-h412dp-land-xhdpi")
        compose.waitForIdle()
        assertTrue(moving())
        assertTrue("\"move\"" in turn())
        assertEquals(1, motion.starts)
        lift()
        assertFalse(moving())
    }

    // The volume buttons.

    /** What was not taken and so is Android's. */
    private var passed = false

    /** Whether Android itself got the last key. */
    private fun reachesAndroid(): () -> Boolean = { passed.also { passed = false } }

    private val both = listOf(
        Triple(KeyEvent.KEYCODE_VOLUME_UP, LEFT_DOWN, LEFT_UP), Triple(KeyEvent.KEYCODE_VOLUME_DOWN, RIGHT_DOWN, RIGHT_UP),
    )

    @Test
    fun volume_up_is_the_left_button_and_volume_down_the_right_one() {
        show(AirSettings(click = AirClick.Volume))
        val android = reachesAndroid()
        for ((code, down, up) in both) {
            press(code, down = true)
            assertEquals("[$down]", pc.all())
            repeat(5) { press(code, down = true, repeat = it + 1) }
            assertEquals("held keys repeat, and that is nothing", "", pc.all())
            press(code, down = false)
            assertEquals("[$up]", pc.all())
            assertFalse("no volume bar", android())
        }
        // Also while one types: then another view has the keys first.
        compose.onNodeWithText("Show keyboard").performClick()
        compose.waitForIdle()
        pc.all()
        press(KeyEvent.KEYCODE_VOLUME_UP, down = true)
        assertEquals("[$LEFT_DOWN]", pc.all())
        press(KeyEvent.KEYCODE_VOLUME_UP, down = false)
        assertEquals("[$LEFT_UP]", pc.all())
        assertFalse(android())
        // Holding drags.
        press()
        press(KeyEvent.KEYCODE_VOLUME_UP, down = true)
        assertTrue("\"move\"" in turn())
        press(KeyEvent.KEYCODE_VOLUME_UP, down = false)
        lift()
        press(KeyEvent.KEYCODE_MUTE, down = true)
        assertTrue("any other key is Android's", android())
    }

    private fun theyChangeTheSound(why: String, android: () -> Boolean) {
        pc.all()
        for ((code, _, _) in both) {
            press(code, down = true)
            assertTrue(why, android())
            press(code, down = false)
            assertTrue(why, android())
        }
        assertFalse(why, "button" in pc.all())
    }

    @Test
    fun otherwise_they_change_the_sound_as_always() {
        show(AirSettings(click = AirClick.Screen))
        val android = reachesAndroid()
        theyChangeTheSound("the screen clicks", android)
        show(AirSettings(click = AirClick.Volume))
        press(KeyEvent.KEYCODE_VOLUME_UP, down = true)
        press(KeyEvent.KEYCODE_VOLUME_UP, down = false)
        assertFalse(android())
        on = false
        compose.waitForIdle()
        theyChangeTheSound("off", android)
        on = true
        link = LinkUi(Phase.Off, "My-PC", null)
        compose.waitForIdle()
        theyChangeTheSound("no PC", android)
        pc.gone = true
        link = online()
        compose.waitForIdle()
        theyChangeTheSound("a PC that does not answer", android)
        pc.gone = false
        link = LinkUi(Phase.Off, "My-PC", null)
        compose.waitForIdle()
        link = online()
        compose.waitForIdle()
        calls.now = true
        theyChangeTheSound("it rings", android)
        calls.now = false
        here = false
        compose.waitForIdle()
        theyChangeTheSound("another page", android)
        here = true
        arranging = true
        compose.waitForIdle()
        theyChangeTheSound("arranging", android)
    }

    @Test
    fun a_press_that_was_taken_is_taken_to_its_end_also_when_the_page_is_left() {
        show(AirSettings(click = AirClick.Volume))
        val android = reachesAndroid()
        for (back in listOf(false, true)) for ((code, down, up) in both) {
            press(code, down = true)
            assertEquals("[$down]", pc.all())
            here = false
            compose.waitForIdle()
            repeat(3) {
                press(code, down = true, repeat = it + 1)
                assertFalse("held on", android())
            }
            here = back
            compose.waitForIdle()
            press(code, down = true, repeat = 4)
            assertFalse("held on", android())
            press(code, down = false)
            assertFalse("let go", android())
            assertEquals("once", 2, pc.all().split(up).size)
            press(code, down = true)
            assertEquals("the next one is as always", !back, android())
            press(code, down = false)
            here = true
            compose.waitForIdle()
            pc.all()
        }
    }

    /** A headset or a remote: its buttons are for its sound. */
    @Test
    fun the_volume_buttons_of_another_device_stay_android_s() {
        show(AirSettings(click = AirClick.Volume))
        val android = reachesAndroid()
        val builder = Class.forName("android.view.InputDevice\$Builder")
        fun device(external: Boolean): InputDevice {
            val made = builder.getConstructor().newInstance()
            builder.getMethod("setExternal", Boolean::class.java).invoke(made, external)
            return builder.getMethod("build").invoke(made) as InputDevice
        }
        val remote = device(external = true)
        val phone = device(external = false)
        for ((code, down, _) in both) {
            for (act in listOf(true, false)) {
                press(code, down = act, device = remote)
                assertTrue(android())
            }
            assertEquals("", pc.all())
            press(code, down = true, device = phone)
            assertFalse(android())
            assertEquals("[$down]", pc.all())
            press(code, down = false, device = phone)
            pc.all()
        }
    }

    @Test
    fun the_jolt_of_a_button_does_not_move_the_pointer_off_its_target() {
        show(AirSettings(AirMove.Toggle, AirClick.Volume))
        start(AirMove.Toggle)
        val left = compose.onNodeWithText("Left click").fetchSemanticsNode().boundsInRoot.center
        /** What moves right with it, in the 60 ms after it, and later. */
        fun quietThen(what: String, press: () -> Unit) {
            turn()
            press()
            compose.runOnUiThread { motion.turn(200) }
            compose.waitForIdle()
            assertFalse("$what: at once", "\"move\"" in pc.all())
            assertTrue("$what: after it", "\"move\"" in turn())
        }
        for ((code, _, _) in both) {
            quietThen("volume down") { press(code, down = true) }
            quietThen("volume up") { press(code, down = false) }
        }
        quietThen("button down") { compose.onRoot().performTouchInput { down(left) } }
        quietThen("button up") { compose.onRoot().performTouchInput { up() } }
    }

    @Test
    fun beside_the_circle_a_tap_clicks_also_with_the_volume_buttons() {
        show(AirSettings(click = AirClick.Volume))
        circle().performTouchInput { click() }
        compose.mainClock.advanceTimeBy(500)
        compose.waitForIdle()
        assertFalse("click" in pc.all())
        compose.onNodeWithTag("touchpad").performTouchInput { click(Offset(40f, 40f)) }
        compose.mainClock.advanceTimeBy(500)
        compose.waitForIdle()
        assertTrue("""{"do":"click","button":"left"}""" in pc.all())
    }

    // The screen keeps its direction.

    private val direction get() = compose.activity.requestedOrientation

    @Test
    fun the_screen_keeps_its_direction_while_it_is_on_and_not_longer() {
        on = false
        show()
        // Free, and not what it had: that may be from before Android ended the app.
        val before = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        compose.runOnUiThread { compose.activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE }
        on = true
        compose.waitForIdle()
        on = false
        fun kept(why: String, now: Boolean) {
            compose.waitForIdle()
            assertEquals(why, if (now) ActivityInfo.SCREEN_ORIENTATION_PORTRAIT else before, direction)
        }
        kept("off", false)
        on = true
        kept("on", true)
        link = LinkUi(Phase.Off, "My-PC", null)
        kept("also without the PC", true)
        on = false
        kept("switched off", false)
        on = true
        here = false
        kept("page left", false)
        here = true
        kept("back again", true)
        arranging = true
        kept("the page gives way to another", false)
        arranging = false
        kept("and comes back", true)
        compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        assertEquals("app left", before, direction)
        compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        kept("app in front again", true)
        show(motion = FakeMotion(there = false))
        kept("no gyroscope", false)
    }

    private fun openFull() {
        compose.waitUntil(10_000) {
            compose.onAllNodesWithContentDescription("Full screen").fetchSemanticsNodes().isNotEmpty()
        }
        compose.onNodeWithContentDescription("Full screen").performClick()
        compose.waitForIdle()
    }

    private fun leaveFull() {
        compose.onNodeWithContentDescription("Options").performClick()
        compose.onNodeWithText("Exit full screen").performClick()
        compose.waitForIdle()
    }

    /** The preview over the whole phone wants it lying down. Whoever comes or goes first, it has it so. */
    @Test
    fun the_full_preview_has_its_own_direction_and_the_two_do_not_fight() {
        withPreview()
        on = false
        show()
        val before = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        fun is_(why: String, wanted: Int) {
            compose.waitForIdle()
            assertEquals(why, wanted, direction)
        }
        fun open() {
            openFull()
            is_("open", ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE)
        }
        fun close() = leaveFull()
        // Kept before it, and still after it.
        on = true
        is_("on", ActivityInfo.SCREEN_ORIENTATION_PORTRAIT)
        open()
        close()
        is_("on before and after", ActivityInfo.SCREEN_ORIENTATION_PORTRAIT)
        // Switched off under it.
        open()
        on = false
        is_("off under it", ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE)
        close()
        is_("off after it", before)
        // Switched on under it.
        open()
        on = true
        is_("on under it", ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE)
        close()
        is_("on after it", ActivityInfo.SCREEN_ORIENTATION_PORTRAIT)
        // The page goes with the preview still over it.
        open()
        here = false
        is_("all gone", before)
    }

    // The same with a phone that is turned in the hand, and a screen that turns as Android has it turn.

    private val display get() = app.getSystemService(DisplayManager::class.java).getDisplay(Display.DEFAULT_DISPLAY)

    private fun turnScreen(to: Int) {
        val lying = to == Surface.ROTATION_90 || to == Surface.ROTATION_270
        RuntimeEnvironment.setQualifiers(if (lying) "w915dp-h412dp-land-xhdpi" else "w412dp-h915dp-port-xhdpi")
        shadowOf(display).setRotation(to)
        shadowOf(Looper.getMainLooper()).idle()
        compose.waitForIdle()
        assertEquals(to, display.rotation)
    }

    /** How the phone is held. Android turns the screen with it, as far as the app lets it. */
    private var held = Surface.ROTATION_0
        set(value) {
            field = value
            follow()
        }

    private fun follow() {
        compose.waitForIdle()
        val now = display.rotation
        val lying = listOf(Surface.ROTATION_90, Surface.ROTATION_270)
        val next = when (direction) {
            ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED -> held
            ActivityInfo.SCREEN_ORIENTATION_LOCKED -> now
            ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE -> held.takeIf { it in lying } ?: now.takeIf { it in lying } ?: lying[0]
            ActivityInfo.SCREEN_ORIENTATION_PORTRAIT -> Surface.ROTATION_0
            ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE -> Surface.ROTATION_90
            ActivityInfo.SCREEN_ORIENTATION_REVERSE_PORTRAIT -> Surface.ROTATION_180
            ActivityInfo.SCREEN_ORIENTATION_REVERSE_LANDSCAPE -> Surface.ROTATION_270
            else -> error("asked for $direction")
        }
        if (next != now) turnScreen(next)
    }

    private fun switch() {
        compose.onNodeWithContentDescription("Air mouse").performClick()
        follow()
    }

    private fun screenIs(why: String, rotation: Int) {
        follow()
        assertEquals(why, rotation, display.rotation)
    }

    @Test
    fun after_the_full_preview_the_screen_is_upright_again_with_the_phone_still_sideways() {
        withPreview()
        on = false
        show()
        switch()
        for (move in listOf(AirMove.Hold, AirMove.Toggle)) {
            held = Surface.ROTATION_0
            show(AirSettings(move))
            openFull()
            held = Surface.ROTATION_90
            screenIs("$move, over the phone", Surface.ROTATION_90)
            leaveFull()
            screenIs("$move, left", Surface.ROTATION_0)
        }
        switch()
        screenIs("free again", Surface.ROTATION_90)
    }

    @Test
    fun coming_back_with_the_phone_sideways_the_screen_is_upright() {
        on = false
        show()
        switch()
        held = Surface.ROTATION_90
        screenIs("rolled in the hand", Surface.ROTATION_0)
        compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        screenIs("another app", Surface.ROTATION_90)
        compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        screenIs("the app again", Surface.ROTATION_0)
        here = false
        screenIs("another page", Surface.ROTATION_90)
        here = true
        screenIs("the page again", Surface.ROTATION_0)
        arranging = true
        screenIs("the rows are arranged", Surface.ROTATION_90)
        arranging = false
        screenIs("and done", Surface.ROTATION_0)
    }

    @Test
    fun it_stays_whichever_way_it_was_when_switched_on() {
        on = false
        show()
        val all = listOf(Surface.ROTATION_0, Surface.ROTATION_90, Surface.ROTATION_180, Surface.ROTATION_270)
        for (first in all) for (then in all - first) {
            held = first
            screenIs("off", first)
            switch()
            held = then
            screenIs("$first, then held $then", first)
            here = false
            screenIs("$first, page left", then)
            here = true
            screenIs("$first, back again", first)
            switch()
            screenIs("off again", then)
        }
    }

    @Test
    fun a_press_that_began_as_a_click_never_ends_as_a_change_of_the_sound() {
        show(AirSettings(click = AirClick.Volume))
        val android = reachesAndroid()
        press(KeyEvent.KEYCODE_VOLUME_UP, down = true)
        on = false
        compose.waitForIdle()
        assertTrue("let go at once", LEFT_UP in pc.all())
        press(KeyEvent.KEYCODE_VOLUME_UP, down = true, repeat = 1)
        press(KeyEvent.KEYCODE_VOLUME_UP, down = false)
        assertFalse(android())
        // And the other way round: what Android has is Android's.
        press(KeyEvent.KEYCODE_VOLUME_UP, down = true)
        on = true
        compose.waitForIdle()
        pc.all()
        press(KeyEvent.KEYCODE_VOLUME_UP, down = true, repeat = 1)
        assertTrue(android())
        press(KeyEvent.KEYCODE_VOLUME_UP, down = false)
        assertTrue(android())
        assertEquals("", pc.all())
    }

    // Settings.

    @Test
    fun the_settings_are_its_own_and_are_kept() {
        show()
        compose.onNodeWithContentDescription("Air mouse settings").performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("air panel").assertExists()
        compose.onNodeWithTag("touchpad panel").assertDoesNotExist()
        compose.onNodeWithText("Hold").assertIsSelected()
        compose.onNodeWithText("Screen").assertIsSelected()
        fun says(what: String) = compose.onNodeWithContentDescription(what).assertExists()
        says("Tap the circle: Left click. Two fingers: Right click")
        compose.onNodeWithText("Toggle").performClick()
        compose.waitForIdle()
        says("Tap beside the circle: Left click. Two fingers: Right click")
        compose.onNodeWithText("Tap to start", useUnmergedTree = true).assertExists()
        compose.onNodeWithText("Volume buttons").performClick()
        compose.waitForIdle()
        says("Volume up: Left click. Volume down: Right click")
        compose.onNodeWithTag("air speed").performScrollTo()
            .performSemanticsAction(SemanticsActions.SetProgress) { val _ = it(230f) }
        compose.waitForIdle()
        compose.onNodeWithText("230%").assertExists()
        assertEquals(AirSettings(AirMove.Toggle, AirClick.Volume, 230), AirPrefs(app).read())
        assertEquals("the touchpad's stays", 100, TouchpadPrefs(app).read().sensitivity)
        // The circle works beside its settings.
        circle().performTouchInput { click() }
        compose.waitForIdle()
        assertTrue(moving())
        // Off, the same button has the touchpad's.
        compose.onNodeWithContentDescription("Air mouse").performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("air panel").assertDoesNotExist()
        compose.onNodeWithTag("touchpad panel").assertExists()
        assertFalse(motion.listening)
    }

    // Reach and cost.

    @Test
    fun a_screen_reader_starts_and_stops_what_it_cannot_hold() {
        show()
        fun does(name: String) {
            val action = circle().fetchSemanticsNode().config[SemanticsActions.CustomActions].single()
            assertEquals(name, action.label)
            compose.runOnUiThread { action.action() }
            compose.waitForIdle()
        }
        circle().assertHasClickAction()
        assertEquals(
            "Air mouse. Hold and move the phone. Tap to click",
            circle().fetchSemanticsNode().config[SemanticsProperties.ContentDescription].single(),
        )
        assertTrue(circleSays("Not moving"))
        does("Start")
        assertTrue(moving())
        does("Stop")
        assertFalse(moving())
        circle().performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        assertTrue("""{"do":"click","button":"left"}""" in pc.all())
        // Nothing is held: it says how to stop it, and does that.
        does("Start")
        val said = circle().fetchSemanticsNode().config.let {
            it[SemanticsProperties.ContentDescription] + it[SemanticsProperties.StateDescription]
        }.joinToString(". ")
        assertEquals("Air mouse. Double tap to stop. Moving", said)
        compose.onNodeWithText("Let go to stop", useUnmergedTree = true).assertDoesNotExist()
        circle().performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        assertFalse(moving())
        assertFalse("click" in pc.all())
        // A finger does the same.
        does("Start")
        circle().performTouchInput { click() }
        compose.waitForIdle()
        assertFalse(moving())
        assertFalse("click" in pc.all())
        // And one that holds it is told to let go.
        press()
        assertEquals(
            "Air mouse. Let go to stop",
            circle().fetchSemanticsNode().config[SemanticsProperties.ContentDescription].single(),
        )
        lift()
        show(AirSettings(AirMove.Toggle))
        circle().performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        assertTrue(moving())
        circle().performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        assertFalse(moving())
    }

    private fun staysOn(of: View = compose.activity.window.decorView): Boolean =
        of.keepScreenOn || of is ViewGroup && (0 until of.childCount).any { staysOn(of.getChildAt(it)) }

    @Test
    fun the_screen_stays_on_while_it_moves_and_not_longer() {
        show(AirSettings(AirMove.Toggle))
        assertFalse(staysOn())
        start(AirMove.Toggle)
        assertTrue(staysOn())
        circle().performTouchInput { click() }
        compose.waitForIdle()
        assertFalse(staysOn())
    }
}

/** With the app around it, and the phone's own sensors. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class AirAppTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val app get() = RuntimeEnvironment.getApplication() as TetherApp

    @Test
    fun it_stays_on_from_tab_to_tab_and_its_sensors_run_only_while_held() {
        val sensors = shadowOf(app.getSystemService(Context.SENSOR_SERVICE) as SensorManager)
        for (type in listOf(Sensor.TYPE_GYROSCOPE, Sensor.TYPE_GRAVITY)) {
            sensors.addSensor(SensorBuilder.newBuilder().setType(type).build())
        }
        app.store.savePaired("""{"pc":"ab","name":"My-PC"}""")
        compose.setContent { TetherTheme(dark = true) { AppRoot(app, FakeClipboard(), FakeCheck(available = false)) } }
        compose.waitForIdle()
        compose.onNodeWithText("Keys").performClick()
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Air mouse").assertIsOff().performClick()
        compose.waitForIdle()
        assertTrue(sensors.listeners.isEmpty())
        compose.onNodeWithText("Stats").performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("air circle").assertDoesNotExist()
        compose.onNodeWithText("Keys").performClick()
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Air mouse").assertIsOn()
        @Suppress("UNCHECKED_CAST")
        val ui = PcRepository::class.java.getDeclaredField("_ui").apply { isAccessible = true }
            .get(app.repository) as MutableStateFlow<LinkUi>
        val state = SampleState.copy(input = true)
        ui.value = LinkUi(Phase.Online, "My-PC", state, state)
        compose.waitForIdle()
        compose.onNodeWithTag("air circle").performTouchInput { down(center) }
        compose.waitForIdle()
        assertEquals(1, sensors.listeners.size)
        compose.onNodeWithTag("air circle").performTouchInput { up() }
        compose.waitForIdle()
        assertTrue(sensors.listeners.isEmpty())
    }
}
