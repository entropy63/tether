package app.tether.phone

import android.view.ViewGroup
import android.widget.LinearLayout
import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.tether.phone.camera.CameraNotices
import app.tether.phone.camera.CameraSign
import app.tether.phone.camera.CameraState
import app.tether.phone.camera.Notice
import app.tether.phone.data.ThemeChoice
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Phase
import app.tether.phone.ui.Label
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.home.CameraLine
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.settings.CameraActions
import app.tether.phone.ui.settings.CameraMissing
import app.tether.phone.ui.settings.CameraTile
import app.tether.phone.ui.settings.CameraUi
import app.tether.phone.ui.settings.SettingsActions
import app.tether.phone.ui.settings.SettingsScreen
import app.tether.phone.ui.settings.SettingsUi
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LightColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherColors
import app.tether.phone.ui.theme.TetherTheme
import app.tether.phone.ui.theme.inter
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.util.Locale
import java.util.TimeZone

private const val PHONE = "w412dp-h915dp-xhdpi"
private const val TABLET = "w1318dp-h824dp-xhdpi"

/** Pictures of the PC camera's rows, its line on Home, its sign and its notices. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class CameraShotsTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private var text by mutableStateOf(1f)
    private var rtl by mutableStateOf(false)
    private var colors: TetherColors by mutableStateOf(DarkColors)
    private var camera by mutableStateOf(CameraUi())
    private var page by mutableStateOf("settings")
    private var round by mutableIntStateOf(0)

    @Composable
    private fun Page() = when (page) {
        "microphone" -> Microphones()
        "sign" -> TetherTheme(BlackColors) { CameraSign("My-PC", {}, {}) }
        "home" -> WithBottomBar(Tab.Home, {}) {
            HomeScreen(
                homeUi(LinkUi(Phase.Online, "My-PC", SampleState, SampleState)), HomeActions(), phoneName = "Galaxy S23 Ultra",
                top = { CameraLine({}, {}) },
            )
        }
        else -> WithBottomBar(Tab.Settings, {}) {
            SettingsScreen(
                SettingsUi(
                    ThemeChoice.Dark, emptyList(), "My-PC", Phase.Online, null, "0.0.0", localNetworkMissing = false,
                    access = Allowed, camera = camera,
                ),
                SettingsActions(),
            )
        }
    }

    private fun start() {
        Locale.setDefault(Locale.UK)
        TimeZone.setDefault(TimeZone.getTimeZone("UTC"))
        compose.setContent {
            CompositionLocalProvider(
                LocalDensity provides Density(LocalDensity.current.density, text),
                LocalLayoutDirection provides if (rtl) LayoutDirection.Rtl else LayoutDirection.Ltr,
            ) {
                TetherTheme(colors) {
                    Box(Modifier.fillMaxSize().background(LocalColors.current.window)) { key(round) { Page() } }
                }
            }
        }
    }

    private fun take(name: String, themes: String = "dark", scrollTo: String? = null) {
        for (theme in themes.split(' ')) {
            colors = mapOf("dark" to DarkColors, "black" to BlackColors, "light" to LightColors).getValue(theme)
            round++
            compose.waitForIdle()
            if (scrollTo != null) compose.onNodeWithText(scrollTo).performScrollTo()
            compose.waitForIdle()
            captureScreenRoboImage("${System.getProperty("tether.shots")}/$name-$theme.png")
        }
    }

    private val all = "dark light black"
    private val last = "Tailscale address or name"

    @Test
    @Config(qualifiers = PHONE)
    fun settings_on_a_phone() {
        start()
        take("camera-settings-off", all, last)
        camera = CameraUi(on = true)
        take("camera-settings-on", all, last)
        camera = CameraUi(on = true, other = "My tablet")
        take("camera-settings-other", all, last)
        camera = CameraUi(on = true, light = true, vibrate = true, missing = CameraMissing.OffOnPc, lightMissing = true)
        take("camera-settings-missing", "dark light", last)
        rtl = true
        camera = CameraUi(on = true, other = "My tablet")
        take("camera-settings-rtl", scrollTo = last)
        rtl = false
        text = 2f
        take("camera-settings-large", scrollTo = "When locked")
        take("camera-settings-large-lower", scrollTo = last)
        take("camera-settings-large-upper", scrollTo = "My tablet is the camera now")
    }

    /** One picture for the owner, with its name in it. */
    @Test
    @Config(qualifiers = "sw411dp-w1268dp-h670dp-xhdpi")
    fun the_microphone_for_recordings() {
        page = "microphone"
        start()
        take("camera-microphone")
    }

    @Composable
    private fun Microphones() = Column(Modifier.padding(24.dp), Arrangement.spacedBy(18.dp)) {
        Label("Built 5 - Microphone on the phone", inter(22f, 750))
        Row(horizontalArrangement = Arrangement.spacedBy(20.dp)) {
            for ((name, ui) in listOf(
                "Off (at first)" to CameraUi(on = true),
                "On" to CameraUi(on = true, sound = true),
                "Refused by Android" to CameraUi(on = true, soundRefused = true),
            )) {
                Column(Modifier.width(388.dp), Arrangement.spacedBy(8.dp)) {
                    Label(name, inter(15f, 650))
                    CameraTile(ui, CameraActions())
                }
            }
        }
    }

    @Test
    @Config(qualifiers = TABLET)
    fun settings_on_a_tablet() {
        start()
        camera = CameraUi(on = true, vibrate = null)
        take("camera-tablet-on", all, last)
        camera = CameraUi(on = true, vibrate = null, other = "My phone")
        take("camera-tablet-other", scrollTo = last)
    }

    @Test
    @Config(qualifiers = PHONE)
    fun home_while_the_camera_is_on() {
        page = "home"
        start()
        take("camera-home", all)
        rtl = true
        take("camera-home-rtl")
        rtl = false
        text = 2f
        take("camera-home-large")
    }

    @Test
    @Config(qualifiers = TABLET)
    fun home_on_a_tablet() {
        page = "home"
        start()
        take("camera-tablet-home", "dark light")
    }

    @Test
    @Config(qualifiers = PHONE)
    fun the_sign() {
        page = "sign"
        start()
        take("camera-sign", "dark light")
        text = 2f
        take("camera-sign-large")
    }

    @Test
    @Config(qualifiers = TABLET)
    fun the_sign_on_a_tablet() {
        page = "sign"
        start()
        take("camera-tablet-sign")
    }

    @Test
    @Config(qualifiers = PHONE)
    fun the_notices() {
        RuntimeEnvironment.setQualifiers("+night")
        val app = RuntimeEnvironment.getApplication()
        val notices = CameraNotices(app)
        val shown = Notice.entries.filter { it != Notice.None && it != Notice.Again && it != Notice.Tap }
            .map { notices.notice(CameraState(it)) } + notices.asking(CameraState(Notice.Tap)) + notices.asking(CameraState(Notice.Again))
        for ((part, some) in shown.chunked(4).withIndex()) {
            compose.runOnUiThread { lay(app, some) }
            compose.waitForIdle()
            captureScreenRoboImage("${System.getProperty("tether.shots")}/camera-notices-${part + 1}.png")
        }
    }

    private fun lay(app: android.app.Application, shown: List<android.app.Notification>) {
        compose.activity.setContentView(
            LinearLayout(compose.activity).apply {
                orientation = LinearLayout.VERTICAL
                setBackgroundColor(0xFF1B1D24.toInt())
                for (notice in shown) {
                    addView(noticeView(app, notice, open = true, night = true, text = 1f, wide = 388), ViewGroup.LayoutParams(-1, -2))
                }
            },
        )
    }
}
