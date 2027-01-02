package app.tether.phone

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.unit.Density
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Mic
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeBox
import app.tether.phone.ui.home.HomeLayout
import app.tether.phone.ui.home.HomeLayouts
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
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

/** Pictures of the button that makes the PC's monitors black, in both forms of the Power box. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class BlackScreensShotsTest {
    @get:Rule val compose = createComposeRule()

    private data class Shot(
        val name: String, val black: Boolean?, val dark: Boolean, val small: Boolean = false, val text: Float = 1f,
    )

    private fun pictures(width: String) {
        Locale.setDefault(Locale.UK)
        TimeZone.setDefault(TimeZone.getTimeZone("UTC"))
        val full = SampleState.copy(apps = true, gamepad = true, mixer = true, mic = Mic(80, false), downloads = true)
        var shot by mutableStateOf(Shot("on", true, true))
        compose.setContent {
            val state: PcState = full.copy(black = shot.black)
            fun of(usual: HomeLayout) = if (shot.small) usual.resized(HomeBox.Power, wide = false) else usual
            TetherTheme(if (shot.dark) DarkColors else LightColors) {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, shot.text)) {
                    key(shot) {
                        Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                            WithBottomBar(Tab.Home, {}) {
                                HomeScreen(
                                    homeUi(LinkUi(Phase.Online, "My-PC", state, state)), HomeActions(),
                                    wallTime = { 14 * 3_600_000L + 5 * 60_000L },
                                    layouts = HomeLayouts(of(HomeLayout.ONE), of(HomeLayout.TWO)),
                                )
                            }
                        }
                    }
                }
            }
        }
        listOf(
            Shot("off-dark", false, true), Shot("on-dark", true, true),
            Shot("off-light", false, false), Shot("on-light", true, false),
            Shot("old-pc-dark", null, true),
            Shot("small-off-dark", false, true, small = true), Shot("small-on-dark", true, true, small = true),
            Shot("large-text-dark", false, true, text = 2f), Shot("large-text-small-dark", true, true, true, 2f),
        ).forEach {
            shot = it
            compose.waitForIdle()
            captureScreenRoboImage("${System.getProperty("tether.shots")}/black/$width-${it.name}.png")
        }
    }

    @Test @Config(qualifiers = "w384dp-h824dp-xhdpi") fun on_a_phone() = pictures("phone")

    @Test @Config(qualifiers = "w360dp-h780dp-xhdpi") fun on_a_narrow_phone() = pictures("narrow")

    @Test @Config(qualifiers = "w1318dp-h824dp-xhdpi") fun on_a_tablet() = pictures("tablet")
}
