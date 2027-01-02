package app.tether.phone

import androidx.compose.ui.unit.Density
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.activity.ComponentActivity
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import app.tether.phone.clip.ClipAccess
import app.tether.phone.clip.CopyCheck
import app.tether.phone.clip.LogAnswer
import app.tether.phone.clip.LogState
import app.tether.phone.clip.SyncStatus
import app.tether.phone.clip.Transfer
import app.tether.phone.data.ThemeChoice
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Phase
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.clip.ClipboardTab
import app.tether.phone.ui.clip.HistoryLock
import app.tether.phone.ui.clip.SetupActions
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.settings.CopyCheckTile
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
import java.util.Locale
import java.util.TimeZone
import kotlinx.coroutines.Dispatchers
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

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

    private var black by mutableStateOf(false)
    private var scene by mutableStateOf<@Composable () -> Unit>({})

    private fun show(tab: Tab?, content: @Composable () -> Unit) {
        scene = content
        compose.setContent {
            TetherTheme(if (black) BlackColors else if (theme == "dark") DarkColors else LightColors) {
                Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                    WithBottomBar(tab, {}) { scene() }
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
        if (theme != "dark") return
        black = true
        compose.waitForIdle()
        captureScreenRoboImage("${System.getProperty("tether.shots")}/clip-black.png")
    }

    private fun received() = SampleClips.filter { it.id in listOf("invoice", "video") } + listOf(
        clip(
            "long", "Quarterly-report-final-version-2-with-all-appendices.pdf",
            app.tether.phone.clip.ClipKind.File, ago = 3, bytes = 4_200_000,
        ),
        clip("photo", "IMG_2041.png", app.tether.phone.clip.ClipKind.Photo, ago = 20, bytes = 2_400_000, files = 1),
    )

    /** With a tablet on the same PC: what was copied there says so. */
    @Test
    fun rows_of_several_devices() {
        val rows = listOf(
            clip("tablet", "Meeting moved to Thursday, 15:30 in the small room", from = "Galaxy Tab"),
            clip("pc", "github.com/example/tether/releases", ago = 9),
            clip("phone", "12 Example Street, Sampletown", ago = 14, fromPhone = true),
            clip(
                "file", "invoice-december.pdf", app.tether.phone.clip.ClipKind.File, ago = 70, bytes = 219_000,
                from = "Galaxy Tab",
            ),
        )
        clipboard(FakeClipboard(rows))
        shot("clip-devices")
    }

    @Test
    fun received_files() {
        clipboard(FakeClipboard(history = received()))
        shot("clip-files")
    }

    @Test
    fun received_files_with_large_text() {
        show(Tab.Clipboard) {
            val density = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(density.density, fontScale = 2f)) {
                ClipboardTab(
                    FakeClipboard(history = received()), HistoryLock(), FakeCheck(true), lockHistory = false,
                    dots = true, turnSyncOn = {}, setup = SetupActions(), now = { CLIP_NOW },
                    decodeOn = Dispatchers.Unconfined,
                )
            }
        }
        shot("clip-files-large")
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
    fun log_access_refused() {
        clipboard(
            FakeClipboard(
                access = Allowed.copy(logsFlowing = false, logRefused = true, notifications = false),
            ),
        )
        shot("clip-log-refused")
    }

    @Test
    fun copy_check() {
        show(null) {
            Column(Modifier.padding(14.dp)) {
                CopyCheckTile(
                    CopyCheck(
                        permission = true, logGroup = true, overlay = true,
                        log = LogState(
                            refused = true, askedInFront = true, windowSeen = false,
                            answer = LogAnswer(LogAnswer.Kind.NO, 1),
                        ),
                    ),
                    {}, {},
                )
            }
        }
        shot("settings-copy-check")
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
                pcName = "My-PC",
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
                homeUi(LinkUi(Phase.Online, "My-PC", SampleState, SampleState)),
                HomeActions(),
                phoneName = "Galaxy S23 Ultra",
            )
        }
        shot("home-nav")
    }

    private fun home(scrolledTo: Int) = show(Tab.Home) {
        HomeScreen(
            homeUi(LinkUi(Phase.Online, "My-PC", SampleState, SampleState)),
            HomeActions(),
            phoneName = "Galaxy S23 Ultra",
            scroll = ScrollState(scrolledTo),
        )
    }

    private val manyClips = SampleClips + (1..6).map { clip("more$it", "Meeting notes, part $it", ago = 3_000L + it) }

    /** As on the S23 Ultra: 24 dp under gesture navigation, 48 dp under three buttons. */
    private fun underBar(name: String, navigation: Int, content: () -> Unit) {
        content()
        compose.insets(compose.activity, navigation)
        shot(name)
    }

    @Test
    @Config(qualifiers = "w384dp-h824dp-xhdpi")
    fun under_the_bar_home() = underBar("fade-home", 24) { home(scrolledTo = 0) }

    @Test
    @Config(qualifiers = "w384dp-h824dp-xhdpi")
    fun under_the_bar_home_three_buttons() = underBar("fade-home-3b", 48) { home(scrolledTo = 0) }

    @Test
    @Config(qualifiers = "w384dp-h824dp-xhdpi")
    fun under_the_bar_home_end() {
        home(scrolledTo = 0)
        compose.insets(compose.activity, 24)
        // Scrolled once the insets are in, so that it stops at the real end of the page.
        compose.onNode(hasScrollAction()).performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, 100_000f) }
        shot("fade-home-end")
    }

    @Test
    @Config(qualifiers = "w384dp-h824dp-xhdpi")
    fun under_the_bar_clipboard() = underBar("fade-clip", 24) { clipboard(FakeClipboard(history = manyClips)) }

    @Test
    @Config(qualifiers = "w384dp-h824dp-xhdpi")
    fun under_the_bar_clipboard_three_buttons() =
        underBar("fade-clip-3b", 48) { clipboard(FakeClipboard(history = manyClips)) }

    @Test
    @Config(qualifiers = "w384dp-h824dp-xhdpi")
    fun under_the_bar_clipboard_ticked() = underBar("fade-clip-ticked", 24) {
        clipboard(FakeClipboard(history = manyClips))
        tick("link", "meeting")
    }

}
