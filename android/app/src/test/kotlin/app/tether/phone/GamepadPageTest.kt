package app.tether.phone

import android.content.Context
import android.content.pm.ActivityInfo
import android.net.wifi.WifiManager
import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.activity.ComponentDialog
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.lifecycle.Lifecycle
import app.tether.phone.input.pad.ButtonSize
import app.tether.phone.input.pad.GamepadPrefs
import app.tether.phone.input.pad.GamepadSettings
import app.tether.phone.input.pad.PadButton
import app.tether.phone.input.pad.PadNo
import app.tether.phone.input.pad.PadOpened
import app.tether.phone.input.pad.PadPort
import app.tether.phone.input.pad.PadSession
import app.tether.phone.input.pad.PadState
import app.tether.phone.screen.PcScreen
import app.tether.phone.screen.ScreenInfo
import app.tether.phone.screen.ScreenOpened
import app.tether.phone.screen.ScreenPhase
import app.tether.phone.screen.ScreenPort
import app.tether.phone.screen.ScreenPrefs
import app.tether.phone.screen.ScreenSession
import app.tether.phone.ui.pad.GamepadPage
import app.tether.phone.ui.pad.GamepadTools
import app.tether.phone.ui.screen.ScreenTools
import app.tether.phone.ui.theme.TetherTheme
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import org.junit.After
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
import org.robolectric.shadows.ShadowDialog

/** A PC whose picture stands still until the viewing ends. */
class FakePicture : ScreenPort {
    val opened = AtomicInteger()
    val cuts = AtomicInteger()
    /** Every try, and how many there were at the same time at most, those that still connect included. */
    val asked = AtomicInteger()
    val most = AtomicInteger()
    private val now = AtomicInteger()
    /** The PC takes until this is over to answer. */
    @Volatile var answers: CountDownLatch? = null
    /** As without a network: the answer comes at once. */
    @Volatile var lost = false
    /** One for each viewing: the end of one is not the end of the next. */
    private val packets = ConcurrentHashMap<Long, LinkedBlockingQueue<ByteArray>>()
    override fun open(ask: String): ScreenOpened {
        asked.incrementAndGet()
        most.accumulateAndGet(now.incrementAndGet(), ::maxOf)
        answers?.await()
        if (lost) {
            now.decrementAndGet()
            return ScreenOpened.No(ScreenPhase.Lost)
        }
        val handle = opened.incrementAndGet().toLong()
        packets[handle] = LinkedBlockingQueue()
        return ScreenOpened.Ok(handle, ScreenInfo(listOf(PcScreen(0, "Main screen", true)), 0, 1280, 720))
    }
    override fun next(handle: Long): ByteArray = packets.getValue(handle).take()
    override fun wantKey(handle: Long) = Unit
    /** The connection breaks. */
    fun drop() { packets.getValue(opened.get().toLong()) += ByteArray(0) }
    override fun cut(handle: Long) {
        now.decrementAndGet()
        cuts.incrementAndGet()
        packets.getValue(handle) += ByteArray(0)
    }
}

/** All that a gamepad page works with, and none of it real. */
class FakeGamepad(context: Context, val port: PadPort) {
    val prefs = GamepadPrefs(context)
    val shaker = FakeShaker()
    val motion = FakeMotion()
    val picture = FakePicture()
    val sessions = mutableListOf<PadSession>()
    /** Added to the real clock. */
    @Volatile var later = 0L
    var metered = false
    val tools = GamepadTools(
        prefs,
        session = { rumble -> PadSession(port, rumble, hurry = {}, retries = longArrayOf(20, 60)).also { sessions += it } },
        shaker = shaker,
        motion = { motion },
        screen = ScreenTools(ScreenPrefs(context), { metered }) { decoder, ask ->
            ScreenSession(picture, decoder, ask, CoroutineScope(SupervisorJob() + Dispatchers.IO), Dispatchers.IO)
        },
        clock = { android.os.SystemClock.uptimeMillis() + later },
    )
}

/** The page at work: from the finger to the PC, and every way out of it. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w824dp-h384dp-land-xhdpi")
class GamepadPageTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val app get() = RuntimeEnvironment.getApplication()
    private var port = FakePadPort()
    private val fake by lazy { FakeGamepad(app, port) }
    private var shown by mutableStateOf(true)
    private var may by mutableStateOf<Boolean?>(true)
    private var sees by mutableStateOf(true)
    private var left = 0

    private fun open(settings: GamepadSettings = GamepadSettings(), visited: Boolean = true) {
        fake.prefs.save(settings)
        fake.prefs.visited = visited
        compose.setContent {
            TetherTheme(dark = true) {
                if (shown) GamepadPage(fake.tools, "My-PC", may, sees) {
                    left++
                    shown = false
                }
            }
        }
        compose.waitForIdle()
    }

    private fun until(what: String, met: () -> Boolean) = compose.waitUntil(what, 5_000) {
        shadowOf(android.os.Looper.getMainLooper()).idle()
        // Without this nobody may tell the page what a test has changed: a test before this one, ended
        // while Compose had something queued, leaves it believing for good that it is told already.
        // (Out of sight there is no page, and it would only wait for one.)
        if (compose.activityRule.scenario.state.isAtLeast(Lifecycle.State.STARTED)) compose.waitForIdle()
        met()
    }

    private fun playing() = until("connected") { fake.sessions.last().ui.value.connected }.also { compose.waitForIdle() }

    /** On the drawing, 824 x 384. */
    private fun TouchInjectionScope.at(x: Float, y: Float) = Offset(x * density, y * density)
    private fun touch(does: TouchInjectionScope.() -> Unit) {
        compose.onNodeWithTag("gamepad").performTouchInput(does)
        compose.waitForIdle()
    }
    private fun hears(state: PadState) = until("$state, and not ${port.states.lastOrNull()}") { port.states.lastOrNull() == state }
    private fun back() {
        compose.runOnUiThread { (ShadowDialog.getLatestDialog() as ComponentDialog).onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
    }

    private fun locks() = shadowOf(app.getSystemService(Context.WIFI_SERVICE) as WifiManager).activeLockCount

    /** Nothing of the page is left. */
    private fun gone(way: String) {
        assertFalse(way, shown)
        assertEquals("$way: once", 1, left)
        until("$way: the thread") { Thread.getAllStackTraces().keys.none { it.name == PadSession.NAME } }
        assertEquals(way, PadState(PadButton.LEAVE), port.states.last())
        assertEquals("$way: the connection", port.opened.size, port.ended.size)
        assertEquals("$way: Wi-Fi", 0, locks())
        assertFalse("$way: sensor", fake.motion.listening)
        until("$way: picture") { fake.picture.opened.get() == fake.picture.cuts.get() }
        assertEquals(way, ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED, compose.activity.requestedOrientation)
        compose.onNodeWithTag("gamepad").assertDoesNotExist()
        assertTrue("$way: shaking", fake.shaker.calls.lastOrNull().let { it == null || it == 0 })
    }

    @After
    fun over() {
        compose.runOnUiThread { shown = false }
        compose.waitForIdle()
        within(3_000, "a thread is left") { fake.sessions.all { it.finished } }
    }

    @Test
    fun fingers_reach_the_pc() {
        open()
        playing()
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE, compose.activity.requestedOrientation)
        assertEquals(1, locks())
        touch {
            down(1, at(134f, 190f))
            moveTo(1, at(134f + 48f, 190f))
            down(2, at(690f, 246f))
            down(3, at(734f, 40f))
        }
        hears(PadState(PadButton.A, rt = 255, lx = 32_767))
        touch { moveTo(2, at(640f, 190f)) }
        hears(PadState(PadButton.X, rt = 255, lx = 32_767))
        touch {
            up(3)
            up(1)
            up(2)
        }
        hears(PadState())
        // A tap on nothing at all is nothing.
        touch {
            down(1, at(300f, 100f + 270f))
            up(1)
        }
        hears(PadState())
    }

    @Test
    fun android_takes_the_touch_away() {
        open()
        playing()
        touch { down(1, at(690f, 246f)) }
        hears(PadState(PadButton.A))
        touch { cancel() }
        hears(PadState())
        touch { down(1, at(690f, 134f)) }
        hears(PadState(PadButton.Y))
    }

    @Test
    fun held_the_cross_leaves_and_touched_it_only_says_so() {
        fake.motion
        open(GamepadSettings(behind = true, aim = true))
        playing()
        touch {
            down(1, at(384f, 332f))
            up(1)
        }
        compose.onNodeWithText("Hold to leave").assertIsDisplayed()
        assertTrue(shown)
        compose.mainClock.autoAdvance = false
        touch { down(1, at(384f, 332f)) }
        compose.mainClock.advanceTimeBy(500)
        assertTrue(shown)
        compose.mainClock.advanceTimeBy(200)
        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
        gone("cross")
    }

    @Test
    fun back_says_how_and_leaves_the_second_time() {
        open(GamepadSettings(behind = true))
        playing()
        back()
        compose.onNodeWithText("Hold the cross to leave").assertIsDisplayed()
        fake.later += 2_100
        back()
        assertTrue(shown)
        fake.later += 1_500
        back()
        gone("back")
    }

    @Test
    fun a_screen_reader_presses_and_leaves_by_name() {
        open()
        playing()
        for (name in listOf(
            "L T", "L B", "Back", "Guide", "Start", "R B", "R T", "Left stick", "Right stick",
            "Up", "Down", "Left", "Right", "A", "B", "X", "Y", "Gamepad settings", "Leave",
        )) compose.onNodeWithContentDescription(name).assertIsDisplayed()
        compose.onNodeWithContentDescription("B").performSemanticsAction(SemanticsActions.OnClick)
        until("B") { PadState(PadButton.B) in port.states }
        hears(PadState())
        compose.onNodeWithContentDescription("Leave").performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        gone("screen reader")
    }

    @Test
    fun taken_away_from_outside_nothing_is_left_either() {
        open(GamepadSettings(aim = true, behind = true))
        playing()
        until("picture") { fake.picture.opened.get() == 1 }
        touch { down(1, at(90f, 52f)) }
        assertTrue(fake.motion.listening)
        left++
        compose.runOnUiThread { shown = false }
        compose.waitForIdle()
        gone("outside")
    }

    @Test
    fun out_of_sight_the_controller_is_out_and_back_it_is_in_again() {
        open(GamepadSettings(aim = true, behind = true))
        playing()
        until("picture") { fake.picture.opened.get() == 1 }
        touch {
            down(1, at(90f, 52f))
            down(2, at(690f, 246f))
        }
        hears(PadState(PadButton.A, lt = 255))
        compose.activityRule.scenario.moveToState(Lifecycle.State.STARTED)
        // Only covered: let go of, and still in.
        hears(PadState())
        assertFalse(fake.motion.listening)
        compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        until("out") { fake.sessions.single().finished }
        assertEquals(PadState(PadButton.LEAVE), port.states.last())
        assertEquals(0, locks())
        until("the picture ended") { fake.picture.cuts.get() == 1 }
        compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        compose.waitForIdle()
        assertEquals(2, fake.sessions.size)
        playing()
        hears(PadState())
        assertEquals(1, locks())
    }

    @Test
    fun each_refusal_says_what_to_do_and_leaves_at_once() {
        val words = mapOf(
            PadNo.NoDriver to "My-PC needs a driver first. Tether on the PC has the button to its download page.",
            PadNo.DriverOff to "The gamepad driver on My-PC is off. Restart My-PC, then try again.",
            PadNo.DriverOld to "The gamepad driver on My-PC is too old. Tether on the PC has the button to its download page.",
            PadNo.Taken to "Another phone is the gamepad of My-PC now.",
            PadNo.NotAllowed to "Tether on My-PC runs as administrator. Start it normally, then try again.",
            PadNo.Failed to "The gamepad did not start on My-PC. Try again.",
        )
        assertEquals(PadNo.entries.toSet() - PadNo.Forgotten, words.keys)
        port.then = PadOpened.No(PadNo.NoDriver)
        open()
        for ((why, text) in words) {
            compose.runOnUiThread { shown = false }
            compose.waitForIdle()
            port.then = PadOpened.No(why)
            compose.runOnUiThread { shown = true }
            compose.waitForIdle()
            until("$why") { compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty() }
            compose.onNodeWithTag("gamepad").assertDoesNotExist()
            compose.onNodeWithText("Leave").assertIsDisplayed()
            assertEquals(0, locks())
            assertEquals(if (why == PadNo.Failed) 1 else 0, compose.onAllNodesWithText("Try again").fetchSemanticsNodes().size)
        }
        port.then = PadOpened.Ok(1)
        compose.onNodeWithText("Try again").performClick()
        playing()
        compose.onNodeWithTag("gamepad").assertIsDisplayed()

        compose.runOnUiThread { shown = false }
        compose.waitForIdle()
        port.then = PadOpened.No(PadNo.Taken)
        compose.runOnUiThread { shown = true }
        compose.waitForIdle()
        until("taken") { compose.onAllNodesWithText("Leave").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("Leave").performClick()
        compose.waitForIdle()
        assertEquals(1, left)
    }

    @Test
    fun removed_on_the_pc_in_mid_game_the_phone_leaves_the_page() {
        open()
        playing()
        touch { down(1, at(690f, 246f)) }
        hears(PadState(PadButton.A))
        port.then = PadOpened.No(PadNo.Forgotten)
        port.answer = -1
        until("left") { !shown }
        assertEquals(1, left)
        compose.onNodeWithText("Try again").assertDoesNotExist()
        until("the thread") { fake.sessions.single().finished }
        assertEquals(0, locks())
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED, compose.activity.requestedOrientation)
    }

    @Test
    fun the_right_is_taken_away_and_given_back_while_it_is_open() {
        open()
        playing()
        compose.runOnUiThread { may = false }
        compose.waitForIdle()
        compose.onNodeWithText("Tether on My-PC runs as administrator. Start it normally, then try again.").assertIsDisplayed()
        until("out") { fake.sessions.single().finished }
        // Out of reach it says nothing: that changes nothing.
        compose.runOnUiThread { may = null }
        compose.waitForIdle()
        assertEquals(1, fake.sessions.size)
        compose.runOnUiThread { may = true }
        compose.waitForIdle()
        playing()
        compose.onNodeWithText("My-PC").assertIsDisplayed()
    }

    /** As after Android ended the app: the PC has not said yet that it knows the gamepad. */
    @Test
    fun a_pc_that_said_nothing_is_not_asked() {
        may = null
        open()
        compose.onNodeWithText("Connecting to My-PC…").assertIsDisplayed()
        assertEquals(0, fake.sessions.size)
        compose.runOnUiThread { may = true }
        compose.waitForIdle()
        playing()
    }

    /** The PC may need seconds for the driver when it is asked the first time. */
    @Test
    fun it_can_be_left_while_the_pc_still_starts_the_controller() {
        val started = CountDownLatch(1)
        val slow = object : PadPort by port {
            override fun open(): PadOpened {
                started.await()
                return port.open()
            }
        }
        val pad = FakeGamepad(app, slow)
        pad.prefs.visited = true
        compose.setContent {
            TetherTheme(dark = true) { if (shown) GamepadPage(pad.tools, "My-PC", may, sees) { shown = false } }
        }
        compose.waitForIdle()
        compose.onNodeWithText("Connecting to My-PC…").assertIsDisplayed()
        compose.mainClock.autoAdvance = false
        touch { down(1, at(384f, 332f)) }
        compose.mainClock.advanceTimeBy(700)
        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
        assertFalse(shown)
        compose.onNodeWithTag("gamepad").assertDoesNotExist()
        assertEquals(0, locks())
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED, compose.activity.requestedOrientation)
        // The answer comes after that: the controller is taken out again at once.
        started.countDown()
        until("the thread") { pad.sessions.single().finished }
        assertTrue(port.states.isNotEmpty() && port.states.all { it == PadState(PadButton.LEAVE) })
        assertEquals(listOf("close"), port.ended)
    }

    @Test
    fun the_name_says_how_the_link_is() {
        port = FakePadPort(PadOpened.Lost, PadOpened.Lost, PadOpened.Lost)
        open()
        compose.onNodeWithText("Connecting to My-PC…").assertIsDisplayed()
        playing()
        compose.onNodeWithText("My-PC").assertIsDisplayed()
        port.answer = 1L shl 49
        until("locked") { compose.onAllNodesWithText("My-PC is locked").fetchSemanticsNodes().isNotEmpty() }
        port.answer = 0
        until("unlocked") { compose.onAllNodesWithText("My-PC").fetchSemanticsNodes().isNotEmpty() }
    }

    @Test
    fun what_is_said_on_the_first_visit_is_said_once() {
        val words = "Some online games with anti-cheat may refuse a controller like this."
        open(visited = false)
        playing()
        until("said") { compose.onAllNodesWithText(words).fetchSemanticsNodes().isNotEmpty() }
        assertTrue(fake.prefs.visited)
        compose.mainClock.advanceTimeBy(8_100)
        compose.onNodeWithText(words).assertDoesNotExist()
        compose.runOnUiThread { shown = false }
        compose.waitForIdle()
        compose.runOnUiThread { shown = true }
        compose.waitForIdle()
        playing()
        compose.onNodeWithText(words).assertDoesNotExist()
    }

    @Test
    fun the_settings_open_change_and_are_kept() {
        open()
        playing()
        touch {
            down(1, at(440f, 332f))
            up(1)
        }
        compose.onNodeWithTag("gamepad settings").assertIsDisplayed()
        compose.onNodeWithText("Large").performClick()
        compose.onNodeWithText("Vibrate with the game").performClick()
        compose.onNodeWithText("Tick when I press").performClick()
        compose.onNodeWithText("Aim by turning the phone").performClick()
        compose.onNodeWithTag("stick feel").performTouchInput {
            down(Offset(width - 2f, height / 2f))
            up()
        }
        compose.waitForIdle()
        assertEquals(
            GamepadSettings(ButtonSize.Large, 150, vibrate = false, tick = false, aim = true), fake.prefs.read(),
        )
        compose.onNodeWithText("150%").assertIsDisplayed()
        // The PC does not show its screen.
        compose.runOnUiThread { sees = false }
        compose.waitForIdle()
        compose.onNodeWithText("Show the PC’s screen behind the buttons").assertIsNotEnabled()
        compose.onNodeWithText("Turn on \"Let the phone see this screen\" in Tether on the PC.").assertExists()
        // Nothing went to the game meanwhile, and Back closes only this.
        assertTrue(port.states.all { it == PadState() })
        back()
        compose.onNodeWithTag("gamepad settings").assertDoesNotExist()
        assertTrue(shown)
        // The larger buttons are where they are drawn, and the stick is quicker.
        touch {
            down(1, at(690f, 188f + 60f))
            down(2, at(134f, 190f))
            moveTo(2, at(134f + 32f, 190f))
        }
        hears(PadState(PadButton.A, lx = 32_767))
    }

    @Test
    fun without_a_gyroscope_there_is_nothing_to_aim_with() {
        val none = GamepadTools(
            fake.prefs, fake.tools.session, fake.shaker, { FakeMotion(there = false) }, fake.tools.screen, fake.tools.clock,
        )
        fake.prefs.visited = true
        compose.setContent { TetherTheme(dark = true) { if (shown) GamepadPage(none, "My-PC", may, sees) { shown = false } } }
        compose.waitForIdle()
        playing()
        compose.onNodeWithContentDescription("Gamepad settings").performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        compose.onNodeWithText("Tick when I press").assertIsDisplayed()
        compose.onNodeWithText("Aim by turning the phone").assertDoesNotExist()
    }

    @Test
    fun the_gyroscope_reads_only_while_lt_is_held() {
        open(GamepadSettings(aim = true))
        playing()
        assertFalse(fake.motion.listening)
        touch { down(1, at(690f, 246f)) }
        assertFalse(fake.motion.listening)
        touch { down(2, at(90f, 52f)) }
        assertTrue(fake.motion.listening)
        // The top edge away, slowly over the threshold: 24 % up.
        val slow = 1.5001f / 57.29578f
        compose.runOnUiThread { fake.motion.listener!!(floatArrayOf(slow, 0f, 0f), floatArrayOf(0f, 0f, 9.8f), 0) }
        hears(PadState(PadButton.A, lt = 255, ry = 7_864))
        // Added to the thumb, and never more than a full push.
        touch {
            down(3, at(560f, 284f))
            moveTo(3, at(560f, 284f - 48f))
        }
        hears(PadState(PadButton.A, lt = 255, ry = 32_767))
        touch { up(3) }
        touch { up(2) }
        assertFalse(fake.motion.listening)
        hears(PadState(PadButton.A))
    }

    @Test
    fun the_picture_comes_after_the_controller_and_goes_with_its_switch() {
        port.then = PadOpened.Lost
        open(GamepadSettings(behind = true))
        Thread.sleep(100)
        compose.waitForIdle()
        assertEquals(0, fake.picture.opened.get())
        port.then = PadOpened.Ok(1)
        playing()
        until("picture") { fake.picture.opened.get() == 1 }
        compose.onNodeWithTag("behind").assertIsDisplayed()
        val before = port.opened.size
        // Off on the PC: the controller stays.
        compose.runOnUiThread { sees = false }
        compose.waitForIdle()
        until("ended") { fake.picture.cuts.get() == 1 }
        compose.onNodeWithTag("behind").assertDoesNotExist()
        compose.runOnUiThread { sees = true }
        compose.waitForIdle()
        until("again") { fake.picture.opened.get() == 2 }
        compose.onNodeWithContentDescription("Gamepad settings").performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        compose.onNodeWithText("Show the PC’s screen behind the buttons").performClick()
        until("ended by the switch") { fake.picture.cuts.get() == 2 }
        assertEquals(before, port.opened.size)
        assertFalse(fake.sessions.single().finished)
    }

    /** Time goes on for the page, and what answers it on another thread gets to do so. */
    private fun later(millis: Int) = repeat(millis / 100) {
        compose.mainClock.advanceTimeBy(100)
        Thread.sleep(2)
        compose.waitForIdle()
    }

    @Test
    fun the_picture_comes_back_however_long_the_network_was_gone() {
        open(GamepadSettings(behind = true))
        playing()
        until("picture") { fake.picture.opened.get() == 1 }
        fake.picture.lost = true
        fake.picture.drop()
        until("ended") { fake.picture.cuts.get() == 1 }
        val since = compose.mainClock.currentTime
        // Not at once, and then every 5 s, though each try fails before the page has looked.
        later(4_000)
        assertEquals(1, fake.picture.asked.get())
        later(56_000)
        val tries = fake.picture.asked.get() - 1
        val wanted = ((compose.mainClock.currentTime - since) / 5_000).toInt()
        assertTrue("$tries, not $wanted", tries in wanted - 1..wanted)
        fake.picture.lost = false
        later(5_500)
        until("back") { fake.picture.opened.get() == 2 }
        later(11_000)
        assertEquals("there it stays", 2, fake.picture.opened.get())
        assertEquals("two at a time", 1, fake.picture.most.get())
        // Out of sight nothing is tried.
        fake.picture.lost = true
        fake.picture.drop()
        until("ended again") { fake.picture.cuts.get() == 2 }
        val before = fake.picture.asked.get()
        compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        repeat(12) {
            compose.mainClock.advanceTimeBy(1_000)
            Thread.sleep(5)
        }
        assertEquals(before, fake.picture.asked.get())
        fake.picture.lost = false
        compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        until("back in sight") { fake.picture.opened.get() == 3 }
        assertEquals("two at a time", 1, fake.picture.most.get())
    }

    /** Gone and back in whatever way while the PC has not answered yet: the next one waits, the controller does not. */
    @Test
    fun the_picture_never_connects_twice_at_a_time() {
        val answers = CountDownLatch(1)
        fake.picture.answers = answers
        try {
            open(GamepadSettings(behind = true))
            playing()
            until("asked") { fake.picture.asked.get() == 1 }
            repeat(2) {
                compose.runOnUiThread { sees = false }
                compose.waitForIdle()
                compose.runOnUiThread { sees = true }
                later(300)
            }
            assertEquals("the switch", 1, fake.picture.asked.get())
            compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
            compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
            playing()
            later(300)
            assertEquals("out of sight", 1, fake.picture.asked.get())
            compose.runOnUiThread { shown = false }
            compose.waitForIdle()
            compose.runOnUiThread { shown = true }
            compose.waitForIdle()
            playing()
            later(300)
            assertEquals("another visit", 1, fake.picture.asked.get())
            touch { down(1, at(690f, 246f)) }
            hears(PadState(PadButton.A))
            touch { up(1) }
            hears(PadState())
        } finally {
            answers.countDown()
        }
        until("the last one") { fake.picture.opened.get() == 2 }
        later(1_000)
        assertEquals("only the last one", 2, fake.picture.asked.get())
        assertEquals("the first one ended", 1, fake.picture.cuts.get())
        assertEquals("two at a time", 1, fake.picture.most.get())
    }

    @Test
    fun the_picture_waits_while_there_is_only_mobile_data() {
        open(GamepadSettings(behind = true))
        playing()
        until("picture") { fake.picture.opened.get() == 1 }
        fake.metered = true
        fake.picture.drop()
        until("ended") { fake.picture.cuts.get() == 1 }
        later(16_000)
        assertEquals("not on mobile data", 1, fake.picture.asked.get())
        fake.metered = false
        later(5_500)
        until("back") { fake.picture.opened.get() == 2 }
        assertEquals("two at a time", 1, fake.picture.most.get())
    }

    /** What a screen reader pressed is let go also when its buttons leave the page meanwhile. */
    @Test
    fun a_button_pressed_by_name_does_not_stay_down() {
        open()
        playing()
        compose.mainClock.autoAdvance = false
        fun press(name: String) = compose.onNodeWithContentDescription(name).performSemanticsAction(SemanticsActions.OnClick)
        press("B")
        compose.mainClock.advanceTimeBy(32)
        hears(PadState(PadButton.B))
        // The next one takes its place, and is not let go with it.
        press("A")
        compose.mainClock.advanceTimeBy(32)
        hears(PadState(PadButton.A))
        compose.mainClock.advanceTimeBy(48)
        Thread.sleep(80)
        assertEquals(PadState(PadButton.A), port.states.last())
        press("Gamepad settings")
        compose.mainClock.advanceTimeBy(300)
        compose.onNodeWithTag("gamepad settings").assertIsDisplayed()
        hears(PadState())
        compose.mainClock.autoAdvance = true
    }

    @Test
    fun the_screen_stays_on_until_ten_minutes_after_the_last_touch() {
        fun on() = compose.runOnUiThread {
            ShadowDialog.getLatestDialog().window!!.decorView.let { root ->
                fun any(v: android.view.View): Boolean = v.keepScreenOn ||
                    (v as? android.view.ViewGroup)?.let { g -> (0 until g.childCount).any { any(g.getChildAt(it)) } } == true
                any(root)
            }
        }
        open(GamepadSettings(behind = true))
        playing()
        assertTrue(on())
        fake.later += 599_000
        compose.mainClock.advanceTimeBy(600_000)
        compose.waitForIdle()
        fake.later += 2_000
        compose.mainClock.advanceTimeBy(11_000)
        compose.waitForIdle()
        assertFalse(on())
        touch {
            down(1, at(690f, 246f))
            up(1)
        }
        assertTrue(on())
    }

    /** Whichever side the camera is on, no button is under it, and a finger finds what it sees. */
    @Test
    fun the_camera_covers_no_button() {
        open()
        playing()
        for ((left, right) in listOf(48 to 0, 0 to 48)) {
            compose.runOnUiThread {
                val given = WindowInsetsCompat.Builder()
                    .setInsets(WindowInsetsCompat.Type.displayCutout(), Insets.of(left * 2, 0, right * 2, 0)).build()
                ViewCompat.dispatchApplyWindowInsets(
                    ShadowDialog.getLatestDialog().findViewById<ViewGroup>(android.R.id.content).getChildAt(0), given,
                )
            }
            compose.waitForIdle()
            fun bounds(name: String) = compose.onNodeWithContentDescription(name).fetchSemanticsNode().boundsInRoot
            assertTrue("${bounds("L T")}", bounds("L T").left / 2 >= left)
            assertTrue("${bounds("B")}", bounds("B").right / 2 <= 824 - right)
            compose.onNodeWithTag("gamepad").performTouchInput { down(1, bounds("B").center) }
            hears(PadState(PadButton.B))
            compose.onNodeWithTag("gamepad").performTouchInput { up(1) }
            hears(PadState())
        }
    }

    @Test
    fun the_game_shakes_the_phone_and_the_switch_ends_that() {
        port.answer = 180
        open()
        until("shaking") { 180 in fake.shaker.calls }
        compose.onNodeWithContentDescription("Gamepad settings").performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        compose.onNodeWithText("Vibrate with the game").performClick()
        until("still") { fake.shaker.calls.last() == 0 }
    }
}
