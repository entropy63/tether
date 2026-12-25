package app.tether.phone

import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import app.tether.phone.clip.ClipAccess
import app.tether.phone.clip.SyncStatus
import app.tether.phone.clip.Transfer
import app.tether.phone.data.ThemeChoice
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Phase
import app.tether.phone.ui.BottomBar
import app.tether.phone.ui.Tab
import app.tether.phone.ui.clip.ClipboardTab
import app.tether.phone.ui.clip.HistoryLock
import app.tether.phone.ui.clip.SetupActions
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.settings.SettingsActions
import app.tether.phone.ui.settings.SettingsScreen
import app.tether.phone.ui.settings.SettingsUi
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme
import app.tether.phone.widget.WidgetButtons
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import kotlinx.coroutines.Dispatchers
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.util.Locale
import java.util.TimeZone

/** The clipboard screens with the bottom bar, with made-up data, dark and light. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class ClipScreenshotTest(private val theme: String) {
    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun themes() = listOf("dark", "light")
    }

    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Before
    fun fixed() {
        Locale.setDefault(Locale.UK)
        TimeZone.setDefault(TimeZone.getTimeZone("UTC"))
    }

    private var scene by mutableStateOf<@Composable () -> Unit>({})

    private fun show(tab: Tab?, content: @Composable () -> Unit) {
        scene = content
        compose.setContent {
            TetherTheme(theme == "dark") {
                Column(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                    Box(Modifier.weight(1f)) { scene() }
                    BottomBar(tab, {})
                }
            }
        }
        compose.waitForIdle()
    }

    private fun shot(name: String) {
        compose.waitForIdle()
        captureScreenRoboImage("${System.getProperty("tether.shots")}/$name-$theme.png")
    }

    private fun clipboard(fake: FakeClipboard = FakeClipboard(), locked: Boolean = false, secure: Boolean = true) =
        show(Tab.Clipboard) {
            ClipboardTab(
                fake, HistoryLock(), FakeCheck(secure), lockHistory = locked || !secure, dots = true,
                turnSyncOn = {}, setup = SetupActions(), now = { CLIP_NOW }, decodeOn = Dispatchers.Unconfined,
            )
        }

    private fun click(text: String) {
        compose.onNodeWithText(text).performClick()
        compose.waitForIdle()
    }

    private fun tick(vararg ids: String) {
        compose.onNodeWithTag("row ${ids.first()}").performTouchInput { longClick() }
        compose.waitForIdle()
        ids.drop(1).forEach { compose.onNodeWithTag("row $it").performClick() }
    }

    @Test
    fun history() {
        clipboard()
        shot("clip")
    }

    @Test
    fun ticked() {
        clipboard()
        tick("link", "meeting")
        shot("clip-ticked")
    }

    @Test
    fun sync_off() {
        clipboard(FakeClipboard(status = SyncStatus.Off))
        shot("clip-off")
    }

    @Test
    fun transfers() {
        val more = SampleClips + clip("photo", "IMG_2041.png", app.tether.phone.clip.ClipKind.Photo, ago = 2000, bytes = 24_000_000, away = true)
        clipboard(
            FakeClipboard(
                history = more,
                status = SyncStatus.Waiting,
                transfers = mapOf(
                    "invoice" to Transfer(90_000, 219_000),
                    "photo" to Transfer(1_000_000, 24_000_000, failed = true),
                ),
            ),
        )
        shot("clip-transfer")
    }

    @Test
    fun saved() {
        clipboard()
        click("Saved")
        shot("clip-saved")
    }

    @Test
    fun add_text() {
        clipboard()
        click("Saved")
        click("Add text")
        compose.onNodeWithTag("Title (optional)").performTextInput("Gate code")
        compose.onNodeWithTag("Text").performTextInput("Ring twice, then wait.")
        shot("clip-add")
    }

    @Test
    fun delete() {
        clipboard()
        tick("link", "meeting")
        click("Delete")
        shot("clip-delete")
    }

    @Test
    fun setup_closed() {
        clipboard(FakeClipboard(access = ClipAccess(false, false, false, false, false)))
        shot("clip-setup")
    }

    @Test
    fun setup_open() {
        clipboard(FakeClipboard(access = ClipAccess(false, false, false, false, false)))
        click("Set up")
        shot("clip-setup-open")
    }

    @Test
    fun log_access_again() {
        clipboard(FakeClipboard(access = Allowed.copy(logsFlowing = false)))
        shot("clip-log-again")
    }

    @Test
    fun locked() {
        clipboard(locked = true)
        shot("clip-lock")
    }

    @Test
    fun no_screen_lock() {
        clipboard(secure = false)
        shot("clip-no-lock")
    }

    @Test
    fun empty() {
        clipboard(FakeClipboard(history = emptyList(), saved = emptyList(), status = SyncStatus.OffOnPc))
        shot("clip-empty")
    }

    private fun settings(access: ClipAccess) = show(null) {
        SettingsScreen(
            SettingsUi(
                theme = ThemeChoice.Dark,
                widgetButtons = WidgetButtons.DEFAULT,
                pcName = "Ali-PC",
                phase = Phase.Online,
                pairedAt = 1_798_070_400_000,
                version = "0.1.0",
                localNetworkMissing = false,
                access = access,
            ),
            SettingsActions(),
        )
    }

    @Test
    fun settings_all_allowed() {
        settings(Allowed)
        shot("settings-clip")
    }

    @Test
    fun settings_missing() {
        settings(ClipAccess(false, false, false, true, false))
        shot("settings-setup")
    }

    @Test
    fun home_with_bar() {
        show(Tab.Home) {
            HomeScreen(
                homeUi(LinkUi(Phase.Online, "Ali-PC", SampleState, SampleState)),
                HomeActions(),
                phoneName = "Galaxy S23 Ultra",
            )
        }
        shot("home-nav")
    }
}
