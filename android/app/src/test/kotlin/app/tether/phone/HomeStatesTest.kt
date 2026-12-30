package app.tether.phone

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.key
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.unit.Density
import app.tether.phone.link.AudioOutput
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Mic
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.link.TimerAction
import app.tether.phone.link.TimerState
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LightColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.util.Locale
import java.util.TimeZone

/** Home as nobody has touched it, for every kind of PC: these pictures are the same before and after a change. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class HomeStatesTest {
    @get:Rule val compose = createComposeRule()

    private val full = SampleState.copy(apps = true, gamepad = true, mixer = true, mic = Mic(80, false))
    private val many = full.outputs + AudioOutput("tv", "Living room TV", false)

    private val states = mapOf(
        "all" to full,
        "plain" to SampleState,
        "three-outputs" to full.copy(outputs = many),
        "no-output" to full.copy(outputs = emptyList()),
        "no-lights" to full.copy(lights = null),
        "no-tv" to full.copy(tvMode = null),
        "no-switches" to full.copy(lights = null, tvMode = null),
        "no-projection" to full.copy(projection = null),
        "no-phone-sound" to full.copy(phoneAudioPaused = null),
        "no-apps" to full.copy(apps = false),
        "no-gamepad" to full.copy(gamepad = false),
        "nothing" to PcState(),
        "timer" to full.copy(timer = TimerState(TimerAction.Sleep, 3600, 3492)),
        "off" to null,
    )

    private fun pictures(width: String) {
        Locale.setDefault(Locale.UK)
        TimeZone.setDefault(TimeZone.getTimeZone("UTC"))
        var now by mutableStateOf(Triple("all", DarkColors, 1f))
        compose.setContent {
            val (name, colors, text) = now
            val state = states[name]
            val density = LocalDensity.current.density
            TetherTheme(colors) {
                CompositionLocalProvider(LocalDensity provides Density(density, text)) {
                    Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                        key(now) {
                            HomeScreen(
                                homeUi(LinkUi(if (state == null) Phase.Off else Phase.Online, "My-PC", state, state ?: full)),
                                HomeActions(),
                                phoneName = "Galaxy S23 Ultra",
                                wallTime = { 14 * 3_600_000L + 5 * 60_000L + 108_000L },
                            )
                        }
                    }
                }
            }
        }
        fun take(name: String, theme: String, text: Float) {
            now = Triple(name, mapOf("dark" to DarkColors, "black" to BlackColors, "light" to LightColors).getValue(theme), text)
            compose.waitForIdle()
            captureScreenRoboImage("${System.getProperty("tether.shots")}/states/$width-$name-$theme-$text.png")
        }
        states.keys.forEach { take(it, "dark", 1f) }
        for (theme in listOf("black", "light")) take("all", theme, 1f)
        for (text in listOf(1.3f, 2f)) for (name in listOf("all", "no-tv", "no-output", "no-apps", "timer")) take(name, "dark", text)
    }

    @Test @Config(qualifiers = "w412dp-h1900dp-xhdpi") fun as_wide_as_an_s23_ultra() = pictures("412")

    @Test @Config(qualifiers = "w360dp-h1900dp-xhdpi") fun on_a_narrow_phone() = pictures("360")
}
