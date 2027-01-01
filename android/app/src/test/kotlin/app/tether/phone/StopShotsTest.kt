package app.tether.phone

import androidx.activity.ComponentActivity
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
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import app.tether.phone.clip.SyncStatus
import app.tether.phone.data.ThemeChoice
import app.tether.phone.link.DownloadsAre
import app.tether.phone.link.DownloadsCard
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Phase
import app.tether.phone.ui.StopWords
import app.tether.phone.ui.clip.ClipboardScreen
import app.tether.phone.ui.clip.SetupActions
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.settings.CameraUi
import app.tether.phone.ui.settings.SettingsActions
import app.tether.phone.ui.settings.SettingsScreen
import app.tether.phone.ui.settings.SettingsUi
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LightColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme
import app.tether.phone.widget.WidgetButtons
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Pictures of "Stop Tether in the background": the row, the question, stopped, and Home's line. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w384dp-h824dp-xhdpi")
class StopShotsTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private enum class Page { Settings, Home, Clipboard }

    private var theme by mutableStateOf("dark")
    private var page by mutableStateOf(Page.Settings)
    private var stopped by mutableStateOf(false)
    private var text by mutableStateOf(1f)
    private var rtl by mutableStateOf(false)

    private fun start() = compose.setContent {
        CompositionLocalProvider(
            LocalDensity provides Density(LocalDensity.current.density, text),
            LocalLayoutDirection provides if (rtl) LayoutDirection.Rtl else LayoutDirection.Ltr,
        ) {
            TetherTheme(mapOf("dark" to DarkColors, "black" to BlackColors, "light" to LightColors).getValue(theme)) {
                Box(Modifier.fillMaxSize().background(LocalColors.current.window)) { key(page) { Shown() } }
            }
        }
    }

    @androidx.compose.runtime.Composable
    private fun Shown() = when (page) {
        Page.Settings -> SettingsScreen(
            SettingsUi(
                theme = ThemeChoice.Dark, widgetButtons = WidgetButtons.DEFAULT, pcName = "My-PC", phase = Phase.Online,
                pairedAt = null, version = "0.1.0", localNetworkMissing = false, access = Allowed, stopped = stopped, tellDownloads = true,
                camera = CameraUi(on = true, stopped = stopped),
            ),
            SettingsActions(stop = { stopped = it }),
        )
        Page.Home -> HomeScreen(
            homeUi(SampleState.copy(downloads = true).let { LinkUi(Phase.Online, "My-PC", it, it) }),
            HomeActions(turnOn = { stopped = false }), phoneName = "Galaxy S23 Ultra", stopped = stopped,
            downloads = DownloadsCard(1, DownloadsAre.Listed, downloading = 2, percent = 43, speed = 22_544_384),
        )
        Page.Clipboard -> ClipboardScreen(
            FakeClipboard(status = SyncStatus.Off), dots = true, check = FakeCheck(), turnSyncOn = {}, setup = SetupActions(),
            stopped = stopped,
        )
    }

    private fun shot(name: String) {
        compose.waitForIdle()
        captureScreenRoboImage("${System.getProperty("tether.shots")}/stop-$name.png")
    }

    private fun press(words: String) {
        compose.onNodeWithText(words).performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
    }

    private fun all(name: String) {
        page = Page.Settings
        stopped = false
        compose.waitForIdle()
        compose.onNodeWithText(StopWords.STOP).performScrollTo()
        shot("row-$name")
        press(StopWords.STOP)
        shot("question-$name")
        compose.onNodeWithText(StopWords.YES).performScrollTo().performClick()
        compose.waitForIdle()
        compose.onNodeWithText(StopWords.NOW).performScrollTo()
        shot("stopped-$name")
        page = Page.Home
        shot("home-$name")
        page = Page.Clipboard
        shot("clipboard-$name")
    }

    private fun hard(where: String) {
        text = 2f
        all("$where-large")
        rtl = true
        all("$where-large-rtl")
        text = 1f
        all("$where-rtl")
    }

    @Test
    fun phone() {
        start()
        for (it in listOf("dark", "black", "light")) {
            theme = it
            all("phone-$it")
        }
        hard("phone")
    }

    @Test
    @Config(qualifiers = "w360dp-h780dp-xhdpi")
    fun narrow_phone() {
        start()
        hard("narrow")
    }

    @Test
    @Config(qualifiers = "w1318dp-h824dp-land-xhdpi")
    fun tablet() {
        start()
        for (it in listOf("dark", "light")) {
            theme = it
            all("tablet-$it")
        }
        hard("tablet")
    }
}
