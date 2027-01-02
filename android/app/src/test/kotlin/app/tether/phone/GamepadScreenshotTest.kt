package app.tether.phone

import androidx.activity.ComponentActivity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import app.tether.phone.input.pad.ButtonSize
import app.tether.phone.input.pad.GamepadSettings
import app.tether.phone.input.pad.PadNo
import app.tether.phone.input.pad.PadOpened
import app.tether.phone.ui.pad.GamepadPage
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LightColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import kotlin.math.cos
import kotlin.math.sin
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The pictures of the drawing, taken of the page itself with a PC that is not there. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w824dp-h384dp-land-xhdpi")
class GamepadScreenshotTest(private val theme: String) {
    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun themes() = listOf("dark", "light", "black")
    }

    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private var port = FakePadPort()
    private val fake by lazy { FakeGamepad(RuntimeEnvironment.getApplication(), port) }
    private var shown by mutableStateOf(true)

    private fun show(settings: GamepadSettings = GamepadSettings(), visited: Boolean = true, connected: Boolean = true) {
        fake.prefs.save(settings)
        fake.prefs.visited = visited
        val colors = mapOf("dark" to DarkColors, "light" to LightColors, "black" to BlackColors).getValue(theme)
        compose.setContent {
            TetherTheme(dark = theme != "light") {
                CompositionLocalProvider(LocalColors provides colors) {
                    if (shown) GamepadPage(fake.tools, "My-PC", may = true, sees = true) { shown = false }
                }
            }
        }
        compose.waitForIdle()
        if (connected) compose.waitUntil(5_000) { fake.sessions.last().ui.value.connected }
        compose.waitForIdle()
    }

    private fun take(name: String) {
        compose.waitForIdle()
        captureScreenRoboImage("${System.getProperty("tether.shots")}/gamepad-$name-$theme.png")
    }

    /** As in the drawing: the left thumb up and to the right, A, and RT halfway. */
    private fun hold(scale: Float = 1f) {
        compose.onNodeWithTag("gamepad").performTouchInput {
            fun at(x: Float, y: Float) = Offset(x * scale * density, y * scale * density)
            val angle = Math.toRadians(-38.0)
            down(1, at(126f, 212f))
            moveTo(1, at(126f + 48 * 0.9f * cos(angle).toFloat(), 212f + 48 * 0.9f * sin(angle).toFloat()))
            down(2, at(690f, 246f))
            down(3, at(734f, 44f))
            moveTo(3, at(734f, 72f))
        }
    }

    private fun settings() {
        compose.onNodeWithContentDescription("Gamepad settings").performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
    }

    @After
    fun over() {
        compose.runOnUiThread { shown = false }
        compose.waitForIdle()
        within(3_000, "a thread is left") { fake.sessions.all { it.finished } }
    }

    @Test
    fun at_rest() {
        show()
        take("rest")
    }

    @Test
    fun in_use() {
        show()
        hold()
        take("use")
    }

    @Test
    fun d_pad_sticks_pressed_and_every_upper_button() {
        show()
        compose.onNodeWithTag("gamepad").performTouchInput {
            fun at(x: Float, y: Float) = Offset(x * density, y * density)
            for (x in listOf(134f, 560f)) {
                val finger = x.toInt()
                down(finger, at(x, 220f))
                up(finger)
                down(finger, at(x, 220f))
            }
            down(1, at(264f + 40f, 284f - 40f))
            listOf(90f, 216f, 334f, 412f, 490f, 608f).forEachIndexed { i, x -> down(i + 2, at(x, 52f)) }
        }
        take("all")
    }

    @Test
    fun the_settings() {
        show()
        settings()
        take("settings")
    }

    @Test
    fun behind() {
        show(GamepadSettings(behind = true))
        compose.waitUntil(5_000) { fake.picture.opened.get() == 1 }
        take("behind")
        hold()
        take("behind-use")
    }

    @Test
    fun small_and_large_buttons() {
        show(GamepadSettings(ButtonSize.Small))
        hold()
        take("small")
        compose.onNodeWithTag("gamepad").performTouchInput {
            up(1)
            up(2)
            up(3)
        }
        settings()
        compose.onNodeWithText("Large").performSemanticsAction(SemanticsActions.OnClick)
        compose.onNodeWithContentDescription("Close").performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        hold()
        take("large")
    }

    @Test
    fun refused() {
        port = FakePadPort(PadOpened.No(PadNo.NoDriver))
        show(connected = false)
        compose.waitUntil(5_000) { fake.sessions.last().finished }
        take("refused")
        compose.runOnUiThread { shown = false }
        compose.waitForIdle()
        port.then = PadOpened.No(PadNo.Failed)
        compose.runOnUiThread { shown = true }
        compose.waitForIdle()
        compose.waitUntil(5_000) { fake.sessions.last().finished }
        take("failed")
    }

    @Test
    fun connecting_first_visit_and_leaving() {
        port.then = PadOpened.Lost
        show(visited = false, connected = false)
        take("connecting")
        port.then = PadOpened.Ok(1)
        compose.waitUntil(5_000) { fake.sessions.last().ui.value.connected }
        take("first")
        compose.mainClock.advanceTimeBy(9_000)
        compose.mainClock.autoAdvance = false
        compose.onNodeWithTag("gamepad").performTouchInput { down(1, Offset(384f * density, 332f * density)) }
        compose.waitForIdle()
        compose.mainClock.advanceTimeBy(400)
        take("leaving")
        compose.onNodeWithTag("gamepad").performTouchInput { up(1) }
        compose.mainClock.autoAdvance = true
    }

    @Test
    @Config(fontScale = 2f)
    fun large_text() {
        show(visited = false)
        take("text")
        settings()
        take("text-settings")
    }

    @Test
    @Config(qualifiers = "w740dp-h360dp-land-xhdpi")
    fun a_smaller_phone() {
        show()
        hold(740f / 824f)
        take("740")
        // Its small buttons stand where a finger finds them.
        val leave = compose.onNodeWithContentDescription("Leave").fetchSemanticsNode().boundsInRoot
        assertTrue("$leave", leave.left / 2 in 320f..325f && leave.bottom / 2 <= 360f)
        compose.onNodeWithTag("gamepad").performTouchInput {
            up(1)
            up(2)
            up(3)
        }
        settings()
        take("740-settings")
    }

    /** A tablet turns only when it is turned: the page is used upright too. */
    @Test
    @Config(qualifiers = "w824dp-h1318dp-port-xhdpi")
    fun an_upright_tablet() {
        show()
        compose.mainClock.advanceTimeBy(1_000)
        take("tablet-upright")
        for (button in listOf("Leave", "Gamepad settings")) {
            val at = compose.onNodeWithContentDescription(button).fetchSemanticsNode().boundsInRoot
            assertTrue("$button $at", at.width >= 96f && at.bottom <= 1318 * 2)
        }
        settings()
        take("tablet-upright-settings")
    }

    @Test
    @Config(qualifiers = "w1318dp-h824dp-land-xhdpi")
    fun a_tablet_lying_down() {
        show()
        take("tablet-lying")
    }
}
