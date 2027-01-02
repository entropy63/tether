package app.tether.phone

import app.tether.phone.screen.PcScreen
import app.tether.phone.screen.Quality
import app.tether.phone.screen.ScreenInfo
import app.tether.phone.screen.ScreenPhase
import app.tether.phone.screen.ScreenUi
import app.tether.phone.screen.ShapeNow
import app.tether.phone.ui.screen.FullActions
import app.tether.phone.ui.screen.FullScreenContent
import app.tether.phone.ui.screen.MatchUi
import app.tether.phone.ui.screen.WhyFit
import app.tether.phone.ui.screen.PaneUi
import app.tether.phone.ui.screen.PcSizeUi
import app.tether.phone.ui.screen.WhySize
import app.tether.phone.screen.ListedSize
import app.tether.phone.screen.PcSize
import app.tether.phone.screen.PcSizes
import app.tether.phone.ui.screen.PreviewSettings
import androidx.compose.ui.test.pinch
import app.tether.phone.ui.screen.PreviewZoom
import app.tether.phone.ui.screen.ScreenPane
import app.tether.phone.ui.screen.ScreenPicker
import app.tether.phone.ui.screen.ScreenPickerSheet
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.layout.padding
import app.tether.phone.ui.settings.AwayTile
import app.tether.phone.ui.settings.HelperSaid
import app.tether.phone.ui.settings.WakeTile
import app.tether.phone.ui.settings.QuickSettingsTile
import app.tether.phone.link.ScreenScale
import app.tether.phone.link.TvSound
import app.tether.phone.link.TvSettings
import app.tether.phone.link.AudioOutput
import android.graphics.Canvas
import android.graphics.ColorFilter
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.drawable.Drawable
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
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
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import app.tether.phone.data.ThemeChoice
import app.tether.phone.find.RingScreen
import app.tether.phone.link.Blocked
import app.tether.phone.link.Usage
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.Tab
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.performTouchInput
import app.tether.phone.ui.keys.AirUi
import app.tether.phone.ui.keys.ArrangeScreen
import app.tether.phone.ui.keys.KeysScreen
import app.tether.phone.ui.keys.KeysUi
import app.tether.phone.ui.keys.PadLayout
import app.tether.phone.ui.keys.PadRow
import app.tether.phone.ui.keys.Strip
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Mic
import app.tether.phone.link.MixerApp
import app.tether.phone.link.MixerUi
import app.tether.phone.ui.Sheet
import app.tether.phone.ui.home.MixerContent
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.link.Projection
import app.tether.phone.link.TimerAction
import app.tether.phone.link.TimerState
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.home.micUi
import app.tether.phone.ui.settings.SettingsActions
import app.tether.phone.ui.settings.SettingsScreen
import app.tether.phone.ui.settings.SettingsUi
import app.tether.phone.ui.settings.ThemeTile
import app.tether.phone.ui.setup.PairScreen
import app.tether.phone.ui.setup.PairState
import app.tether.phone.ui.setup.PairingController
import app.tether.phone.ui.setup.PairingFlow
import app.tether.phone.ui.setup.Permission
import app.tether.phone.ui.setup.PermissionsScreen
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LightColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme
import app.tether.phone.widget.ConfirmCard
import app.tether.phone.widget.PickCard
import app.tether.phone.ui.clip.SyncSetup
import app.tether.phone.ui.clip.SetupActions
import app.tether.phone.ui.settings.CopyCheckTile
import app.tether.phone.clip.CopyCheck
import app.tether.phone.clip.KeptClips
import app.tether.phone.clip.SyncStatus
import app.tether.phone.widget.PlacedSmall
import app.tether.phone.ui.settings.SmallWidgetTile
import app.tether.phone.widget.SmallKind
import app.tether.phone.widget.SmallRoom
import app.tether.phone.widget.smallViews
import app.tether.phone.widget.WidgetButton
import app.tether.phone.widget.WidgetButtons
import app.tether.phone.widget.WidgetModel
import app.tether.phone.widget.widgetViews
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureRoboImage
import com.github.takahirom.roborazzi.captureScreenRoboImage
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import androidx.compose.ui.unit.Density
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.runtime.CompositionLocalProvider
import app.tether.phone.input.AirMouse
import app.tether.phone.input.AirMove
import app.tether.phone.input.AirSettings
import app.tether.phone.input.Latch
import app.tether.phone.input.PadSettings
import app.tether.phone.input.PcModifier
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.util.Locale
import java.util.TimeZone

/** The real composables, rendered on this machine at 412 x 915 dp, dark and light. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class ScreenshotTest(private val theme: String) {
    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun themes() = listOf("dark", "light")
    }

    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val dark get() = theme == "dark"
    private var black by mutableStateOf(false)
    private fun file(name: String) = "${System.getProperty("tether.shots")}/$name-$theme.png"

    @Before
    fun fixed() {
        Locale.setDefault(Locale.UK)
        TimeZone.setDefault(TimeZone.getTimeZone("UTC"))
    }

    private var scene by mutableStateOf<@Composable () -> Unit>({})

    private fun show(content: @Composable () -> Unit) {
        scene = content
        compose.setContent {
            TetherTheme(if (black) BlackColors else if (dark) DarkColors else LightColors) {
                Box(Modifier.fillMaxSize().background(LocalColors.current.window)) { scene() }
            }
        }
        compose.waitForIdle()
    }

    private fun shot(name: String) {
        compose.waitForIdle()
        captureScreenRoboImage(file(name))
    }

    /** Also in Black. */
    private fun shots(name: String) {
        shot(name)
        if (!dark) return
        black = true
        compose.waitForIdle()
        captureScreenRoboImage("${System.getProperty("tether.shots")}/$name-black.png")
    }

    @Composable
    private fun Home(phase: Phase, state: PcState? = SampleState, last: PcState? = SampleState, pc: String = "My-PC") {
        HomeScreen(
            homeUi(LinkUi(phase, pc, state.takeIf { phase == Phase.Online }, last)),
            HomeActions(),
            phoneName = "Galaxy S23 Ultra",
            // 14:05 UTC, 108 seconds after the timer in the sample began.
            wallTime = { 14 * 3_600_000L + 5 * 60_000L + 108_000L },
        )
    }

    @Test
    fun home_on() {
        show { Home(Phase.Online) }
        shots("home-on")
    }

    @Test
    fun home_off() {
        show { Home(Phase.Off) }
        shots("home-off")
    }

    @Test
    fun home_tv_mode() {
        val tv = SampleState.copy(tvMode = true, lights = false, projection = Projection.SecondOnly)
        show { Home(Phase.Online, tv, tv) }
        shots("home-tv")
    }

    // A shorter window, so the page really scrolls and the small header shows.
    @Test
    @Config(qualifiers = "w412dp-h640dp-xhdpi")
    fun home_lower_part() {
        show { Home(Phase.Online) }
        compose.onNodeWithText("Start timer").performScrollTo()
        shot("home-lower")
    }

    @Test
    fun home_timer_waiting() {
        val waiting = SampleState.copy(timer = TimerState(TimerAction.Sleep, 3600, 3492))
        show { Home(Phase.Online, waiting) }
        compose.onNodeWithText("Cancel").performScrollTo()
        shots("home-timer-wait")
    }

    @Test
    fun home_shut_down_confirm() {
        show { Home(Phase.Online) }
        // The first is the power button; the second belongs to the timer.
        compose.onAllNodesWithText("Shut down")[0].performClick()
        shots("home-confirm")
    }

    @Test
    fun home_forgotten() {
        show { Home(Phase.Forgotten) }
        shot("home-forgotten")
    }

    @Test
    fun custom_timer() {
        show { Home(Phase.Online) }
        compose.onNodeWithText("Custom").performScrollTo().performClick()
        shot("custom-timer")
    }

    @Test
    fun pairing() {
        show { PairScreen(PairState.Scanning, Permission.Allowed, Permission.Allowed, {}, {}, {}, {}) }
        shots("pairing")
    }

    @Test
    fun pairing_failed() {
        val failed = PairState.Failed(app.tether.phone.ui.setup.pairError(app.tether.phone.link.LinkCode.Unreachable))
        show { PairScreen(failed, Permission.Allowed, Permission.Allowed, {}, {}, {}, {}, back = {}) }
        shot("pairing-failed")
    }

    private fun asked(current: String?, name: String) {
        val controller = PairingController(CoroutineScope(Dispatchers.Unconfined), { null }, {})
        controller.scanned(codeFor(name))
        show { PairingFlow(controller, current, Permission.Allowed, Permission.Allowed, {}, {}) }
    }

    @Test
    fun pairing_confirm() {
        asked(null, "My-PC")
        shot("pairing-confirm")
    }

    @Test
    fun pairing_replace() {
        asked("My-PC", "Office-PC")
        shot("pairing-replace")
    }

    @Test
    fun pairing_waiting() {
        show {
            PairScreen(PairState.Waiting("My-PC"), Permission.Allowed, Permission.Allowed, {}, {}, {}, {})
        }
        shot("pairing-waiting")
    }

    @Test
    fun permissions() {
        show { PermissionsScreen(Permission.Allowed, Permission.Ask, {}, {}, {}) }
        shot("permissions")
    }

    @Test
    fun settings() {
        show {
            SettingsScreen(
                SettingsUi(
                    theme = ThemeChoice.Dark,
                    widgetButtons = WidgetButtons.DEFAULT,
                    pcName = "My-PC",
                    phase = Phase.Online,
                    pairedAt = 1_798_070_400_000, // 24 Dec 2026
                    version = "0.1.0",
                    localNetworkMissing = false,
                    access = Allowed,
                ),
                SettingsActions(),
            )
        }
        shots("settings")
    }

    @Test
    fun settings_with_the_clipboard_from_before_the_update() {
        show {
            SettingsScreen(
                SettingsUi(
                    theme = ThemeChoice.Dark, widgetButtons = WidgetButtons.DEFAULT, pcName = "My-PC",
                    phase = Phase.Online, pairedAt = 1_798_070_400_000, version = "0.1.0",
                    localNetworkMissing = false, access = Allowed, kept = KeptClips(before = 1_798_070_400_000),
                ),
                SettingsActions(),
            )
        }
        compose.onNodeWithText("Delete now").performScrollTo()
        shots("settings-clipboard-kept")
        black = false
        compose.onNodeWithText("Delete now").performClick()
        compose.waitForIdle()
        shots("settings-clipboard-delete")
        black = false
        compose.onNodeWithText("Cancel").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Put back").performClick()
        compose.waitForIdle()
        shots("settings-clipboard-back")
    }

    @Test
    fun settings_after_the_old_clipboard_was_put_back() {
        show {
            SettingsScreen(
                SettingsUi(
                    theme = ThemeChoice.Dark, widgetButtons = WidgetButtons.DEFAULT, pcName = "My-PC",
                    phase = Phase.Online, pairedAt = 1_798_070_400_000, version = "0.1.0",
                    localNetworkMissing = false, access = Allowed,
                    kept = KeptClips(before = 1_798_070_400_000, after = 1_798_070_400_000),
                ),
                SettingsActions(),
            )
        }
        compose.onAllNodesWithText("Delete now").onLast().performScrollTo()
        shots("settings-clipboard-after")
    }

    /** The four themes, in the theme they are in. */
    @Composable
    private fun Themes(chosen: ThemeChoice) {
        Column(Modifier.padding(14.dp)) { ThemeTile(chosen) {} }
    }

    @Test
    fun the_four_themes() {
        show { Themes(if (black) ThemeChoice.Black else if (dark) ThemeChoice.Dark else ThemeChoice.Light) }
        shots("settings-theme")
    }

    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    fun themes_on_a_narrow_phone() {
        var text by mutableStateOf(1f)
        show { sized(text) { Themes(ThemeChoice.Black) } }
        shot("settings-theme-narrow")
        text = 2f
        shot("settings-theme-narrow-large")
    }

    @Test
    fun away_from_home() {
        show {
            Box(Modifier.padding(14.dp)) {
                AwayTile(listOf("100.64.0.7"), "") {}
            }
        }
        shot("away")
    }

    @Test
    fun wake_through_another_computer() {
        var kept by mutableStateOf("")
        var said by mutableStateOf<HelperSaid?>(null)
        var text by mutableStateOf(1f)
        show { sized(text) { Box(Modifier.padding(14.dp)) { WakeTile(kept, said) {} } } }
        shots("wake-empty")
        val found = HelperSaid.Found("My-PC")
        fun now(address: String, next: HelperSaid) {
            black = false
            kept = address
            said = next
        }
        now("100.101.102.103", found)
        shots("wake-found")
        now("100.101.102.103", HelperSaid.OtherPc("Office-PC", "My-PC"))
        shots("wake-other-pc")
        now("laptop.tail1234.ts.net", HelperSaid.NotReached)
        shots("wake-not-reached")
        now("100.101.102.103", HelperSaid.NotReached)
        text = 2f
        shots("wake-large-text")
    }

    /** As it sits in Settings, under the tile for the away address. */
    @Test
    fun wake_through_another_computer_in_settings() {
        show {
            SettingsScreen(
                SettingsUi(
                    theme = ThemeChoice.Dark, widgetButtons = WidgetButtons.DEFAULT, pcName = "My-PC",
                    phase = Phase.Online, pairedAt = null, version = "0.1.0", localNetworkMissing = false,
                    access = Allowed, awayFromPc = listOf("100.64.0.7"),
                    wakeHelper = "100.101.102.103", helperSaid = HelperSaid.Found("My-PC"),
                ),
                SettingsActions(),
            )
        }
        compose.onNodeWithText("Wake through another computer").performScrollTo()
        shots("wake-in-settings")
    }

    @Test
    fun home_asking_the_other_computer() {
        show {
            HomeScreen(homeUi(LinkUi(Phase.Off, "My-PC", null, SampleState, askingHelper = true)), HomeActions())
        }
        shots("wake-asking")
    }

    @Test
    fun home_away_states() {
        show { Home(Phase.NoNetwork) }
        shot("home-no-network")
    }

    @Test
    fun home_no_away_address() {
        show { Home(Phase.NoAway) }
        shot("home-no-away")
    }

    /** A tab as it sits in the app, with the bar under it. */
    @Composable
    private fun WithBar(tab: Tab, content: @Composable () -> Unit) {
        WithBottomBar(tab, {}, content = content)
    }

    /** What 0.5.0 adds, also with large text. */
    private fun large(content: @Composable () -> Unit): @Composable () -> Unit = {
        val density = LocalDensity.current
        CompositionLocalProvider(LocalDensity provides Density(density.density, 2f), content = content)
    }

    private val tv = PcState(
        tvMode = false, lights = true,
        outputs = listOf(AudioOutput("a", "Speakers", true), AudioOutput("b", "Headset", false)),
        tvSettings = TvSettings(sound = TvSound("tv", "Living room TV")),
    )

    @Test
    fun home_tv_options() {
        show { WithBar(Tab.Home) { Home(Phase.Online, SampleState.copy(tvSettings = TvSettings(), tvSoundMissing = true)) } }
        compose.onNodeWithTag("TV mode options").performScrollTo()
        shot("home-tv-options")
    }

    @Test
    fun tv_sheet() {
        show { Home(Phase.Online, tv) }
        compose.onNodeWithTag("TV mode options").performScrollTo().performClick()
        shot("tv-sheet")
    }

    @Test
    fun settings_quick() {
        show {
            WithBar(Tab.Settings) {
                Box(Modifier.padding(14.dp)) { QuickSettingsTile(null) {} }
            }
        }
        shot("settings-quick")
    }

    @Test
    fun bar_large() {
        show(large { WithBar(Tab.Settings) { Box(Modifier.padding(14.dp)) { QuickSettingsTile("Phone audio added.") {} } } })
        shot("bar-large")
    }

    @Test
    fun home_mixer() {
        show { Home(Phase.Online, SampleState.copy(mixer = true)) }
        shot("home-mixer")
    }

    @Test
    fun mixer_menu() {
        val apps = listOf(
            MixerApp("a1", "Spotify", 80, playing = true),
            MixerApp("a2", "Google Chrome", 55),
            MixerApp("a3", "Discord", 100, muted = true),
            MixerApp("s", "System sounds", 40),
        )
        show {
            Home(Phase.Online, SampleState.copy(mixer = true))
            Sheet({}) { MixerContent("My-PC", MixerUi(apps, 1), {}) }
        }
        shots("mixer-menu")
    }

    private val sounds = SampleState.copy(
        mixer = true, mic = Mic(70, muted = false),
        outputs = listOf("Speakers", "Headphones", "TV", "Monitor", "Earbuds")
            .mapIndexed { i, name -> AudioOutput(name, name, i == 0) },
    )
    private val hushed = sounds.copy(mic = Mic(70, muted = true))

    @Composable
    private fun Sounds(state: PcState = sounds, phase: Phase = Phase.Online) = Home(phase, state, state, "My-PC")

    @Test
    fun home_with_a_microphone_and_five_outputs() {
        show { Sounds() }
        shots("home-sound")
    }

    @Test
    fun home_with_the_microphone_muted() {
        show { Sounds(hushed) }
        shots("home-mic-muted")
    }

    @Test
    fun home_with_a_microphone_out_of_reach() {
        show { Sounds(hushed, Phase.Off) }
        shots("home-sound-off")
    }

    @Test
    fun home_connecting() {
        show { Sounds(phase = Phase.Connecting) }
        shots("home-connecting")
    }

    private val longNames = hushed.copy(
        outputs = listOf(
            AudioOutput("a", "Speakers (High Definition Audio Device)", false),
            AudioOutput("b", "Headset (Wireless Headset Audio Device)", false),
            AudioOutput("c", "Living room TV (High Definition Audio)", true),
        ),
    )

    @Test
    fun home_with_long_names() {
        show { Sounds(longNames) }
        shot("home-outputs-long")
    }

    @Test
    fun home_with_large_text() {
        show { sized(2f) { Sounds(hushed) } }
        shots("home-large")
    }

    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    fun home_on_a_narrow_phone() {
        var text by mutableStateOf(1f)
        show { sized(text) { Sounds(longNames) } }
        shot("home-narrow")
        text = 2f
        shot("home-narrow-large")
    }

    private fun outputSheet(name: String, state: PcState, text: Float = 1f) {
        // A sheet is a window of its own and takes the size of its text from the phone.
        RuntimeEnvironment.setFontScale(text)
        show { Sounds(state) }
        compose.onNodeWithTag("all outputs").performScrollTo().performClick()
        shots(name)
    }

    @Test
    fun output_sheet() = outputSheet("output-sheet", sounds)

    @Test
    fun output_sheet_with_long_names_and_large_text() = outputSheet("output-sheet-large", longNames, text = 2f)

    private fun micSheet(name: String, state: PcState, ui: MixerUi, notice: String? = null) {
        show {
            Sounds(state)
            Sheet({}) { MixerContent("My-PC", ui, {}, micUi(LinkUi(Phase.Online, "My-PC", state)), notice = notice) }
        }
        shots(name)
    }

    private val playing = MixerUi(listOf(MixerApp("a1", "Spotify", 80, playing = true), MixerApp("a2", "Discord", 100, muted = true)), 1)

    @Test
    fun mixer_menu_with_the_microphone() = micSheet("mic-sheet", sounds, playing)

    @Test
    fun mixer_menu_with_the_microphone_muted_and_refused() =
        micSheet("mic-sheet-refused", hushed, playing, "The PC could not do that.")

    @Test
    fun mixer_menu_with_the_microphone_and_no_apps_yet() = micSheet("mic-sheet-asking", sounds, MixerUi())

    @Test
    fun keys() {
        show { WithBar(Tab.Keys) { KeysScreen(KeysUi("My-PC", enabled = true, modifiers = true), {}) } }
        shots("keys")
    }

    /** The PC lets this phone use administrator windows. */
    @Test
    fun keys_admin() {
        show { WithBar(Tab.Keys) { KeysScreen(previewing.copy(adminWindows = true), {}, preview = { pane() }) } }
        shots("keys-admin")
    }

    @Test
    @Config(qualifiers = "w384dp-h824dp-xhdpi")
    fun keys_admin_long_name() {
        val ui = previewing.copy(pcName = "Workshop computer", adminWindows = true)
        show { WithBar(Tab.Keys) { KeysScreen(ui, {}, preview = { pane() }) } }
        shots("keys-admin-long")
    }

    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    fun keys_admin_on_a_narrow_phone() {
        var text by mutableStateOf(1f)
        val ui = previewing.copy(adminWindows = true)
        show { sized(text) { WithBar(Tab.Keys) { KeysScreen(ui, {}, preview = { pane() }) } } }
        shots("keys-admin-narrow")
        black = false
        text = 1.3f
        shots("keys-admin-narrow-text-130")
    }

    private val twoScreens = listOf(PcScreen(0, "Main screen", true), PcScreen(1, "Screen 2", false))

    private val pane: @Composable () -> Unit = { Pane(twoScreens) }

    @Composable
    private fun Pane(screens: List<PcScreen>) {
        val info = ScreenInfo(screens, 0, 1280, 720)
        val scale = trial.copy(percent = 150, undo = null)
        ScreenPane(
            PaneUi(ScreenUi(ScreenPhase.Showing, info, 0.5f to 0.5f), Quality.WIFI, scale = scale),
            { _, _ -> }, {}, {},
        )
    }

    private val previewing = KeysUi("My-PC", enabled = true, modifiers = true, screen = true)

    private val trial = ScreenScale(0, 0, 125, 150, listOf(100, 125, 150, 175, 200, 225), undo = 150)

    @Test
    fun keys_preview() {
        show { WithBar(Tab.Keys) { KeysScreen(previewing, {}, preview = { pane() }) } }
        shot("keys-preview")
    }

    @Composable
    private fun NotDrawn() = ScreenPane(PaneUi(ScreenUi(ScreenPhase.NotDrawn), Quality.WIFI, screens = twoScreens, shown = twoScreens[0]), { _, _ -> }, {}, {})

    @Test
    fun keys_preview_not_drawn() {
        show { WithBar(Tab.Keys) { KeysScreen(previewing, {}, preview = { NotDrawn() }) } }
        shot("keys-preview-not-drawn")
    }

    @Test
    @Config(qualifiers = "w915dp-h412dp-land-xhdpi")
    fun full_screen_not_drawn() {
        show {
            FullScreenContent(PaneUi(ScreenUi(ScreenPhase.NotDrawn), Quality.WIFI, screens = twoScreens, shown = twoScreens[0]), false, { _, _ -> }, FullActions())
        }
        shot("full-not-drawn")
    }

    private fun tablet(name: String) {
        var works by mutableStateOf(true)
        show { WithBar(Tab.Keys) { KeysScreen(previewing, {}, preview = { if (works) pane() else NotDrawn() }) } }
        shot("tablet-$name")
        works = false
        shot("tablet-$name-not-drawn")
    }

    /** 1752 by 2800 pixels. */
    @Test
    @Config(qualifiers = "w876dp-h1400dp-port-xhdpi")
    fun tablet_upright() = tablet("upright")

    @Test
    @Config(qualifiers = "w1400dp-h876dp-land-xhdpi")
    fun tablet_lying() = tablet("lying")

    @Test
    @Config(qualifiers = "w1244dp-h778dp-land-360dpi")
    fun tablet_lying_with_large_things() = tablet("lying-360")

    @Test
    fun keys_preview_with_large_text() {
        show { large { WithBar(Tab.Keys) { KeysScreen(previewing, {}, preview = { pane() }) } }() }
        shot("keys-preview-large")
    }

    @Test
    fun keys_preview_with_one_screen() {
        show { WithBar(Tab.Keys) { KeysScreen(previewing, {}, preview = { Pane(twoScreens.take(1)) }) } }
        shot("keys-preview-one-screen")
    }

    // The same phone with everything drawn larger, and large text.
    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    fun keys_preview_on_a_narrow_phone() {
        show { large { WithBar(Tab.Keys) { KeysScreen(previewing, {}, preview = { pane() }) } }() }
        shot("keys-preview-narrow")
    }

    // The most common size of a phone, with the sizes of text next to the normal one.
    @Test
    @Config(qualifiers = "w360dp-h780dp-xhdpi")
    fun keys_preview_on_a_smaller_phone() {
        var text by mutableStateOf(1f)
        show { sized(text) { WithBar(Tab.Keys) { KeysScreen(previewing, {}, preview = { pane() }) } } }
        shot("keys-preview-360")
        text = 1.1f
        shot("keys-preview-360-text-110")
        text = 1.3f
        shot("keys-preview-360-text-130")
    }

    @Composable
    private fun sized(text: Float, content: @Composable () -> Unit) {
        val density = LocalDensity.current.density
        CompositionLocalProvider(LocalDensity provides Density(density, text), content = content)
    }

    private fun picker(name: String, screens: List<PcScreen>, text: Float = 1f) {
        show { sized(text) { Column(Modifier.padding(18.dp)) { ScreenPicker(screens, 0) {} } } }
        shot(name)
    }

    @Test
    fun screen_picker_without_sizes() = picker("screen-picker-no-sizes", twoScreens)

    @Test
    fun screen_picker_with_an_upright_screen_on_the_left() = picker(
        "screen-picker-upright",
        listOf(PcScreen(0, "Main screen", true, 0, 0, 2560, 1440), PcScreen(1, "Screen 2", false, -1080, -240, 1080, 1920)),
    )

    private val sideBySide = listOf(
        PcScreen(0, "Main screen", true, 0, 0, 2560, 1440), PcScreen(1, "Screen 2", false, 2560, 0, 2560, 1440),
    )

    @Test
    fun screen_picker() = picker("screen-picker", sideBySide)

    @Test
    fun screen_picker_with_large_text() = picker("screen-picker-large", sideBySide, text = 2f)

    @Test
    fun screen_picker_with_uneven_screens() {
        val small = PcScreen(1, "Screen 2", false, 7680, 0, 800, 480)
        picker("screen-picker-uneven", listOf(PcScreen(0, "Main screen", true, 0, 0, 7680, 2160), small))
    }

    // As small as they get: six in a row, on a narrow phone with large text.
    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    fun screen_picker_with_many_screens() {
        val six = (0..5).map { PcScreen(it, "Screen ${it + 1}", it == 0, it * 1920, 0, 1920, 1080) }
        picker("screen-picker-many", six, text = 2f)
    }

    /** As it is opened: over the page. */
    @Test
    fun screen_picker_sheet() {
        show {
            WithBar(Tab.Keys) { KeysScreen(previewing, {}, preview = { pane() }) }
            ScreenPickerSheet(sideBySide.map { if (it.primary) it else it.copy(y = 360, width = 1920, height = 1080) }, 0, {}) {}
        }
        shot("screen-picker-sheet")
    }

    private var first = true

    /** The page as it stands on a phone; with a picture there is something to see in it. */
    private fun page(
        name: String,
        size: Pair<Int, Int> = 1280 to 720,
        phase: ScreenPhase = ScreenPhase.Showing,
        waiting: Boolean = false,
        keyboard: Int = 0,
        text: Float = 1f,
        scale: ScreenScale = trial.copy(percent = 150, undo = null),
        page: KeysUi = previewing,
        layout: PadLayout = PadLayout(),
        air: AirUi? = null,
        /** Two fingers on the picture, a third from its left and top, made it so many times as large. */
        zoomed: Float = 1f,
    ) {
        val screens = listOf(
            PcScreen(0, "Main screen", true, 0, 0, size.first, size.second), PcScreen(1, "Screen 2", false, 2560, 0, 2560, 1440),
        )
        val info = ScreenInfo(screens, 0, size.first, size.second).takeIf { phase == ScreenPhase.Showing && !waiting }
        val ui = PaneUi(
            ScreenUi(phase, info, 0.25f to 0.5f), Quality.WIFI, waiting, scale,
            screens, screens[0],
        )
        black = false
        val zoom = PreviewZoom()
        val content = @Composable {
            sized(text) {
                Phone {
                    KeysScreen(
                        page, {}, settings = PadSettings(layout), air = air,
                        preview = { inline -> if (inline) ScreenPane(ui, { _, _ -> }, {}, {}, zoom = zoom) },
                    )
                }
            }
        }
        if (first) show(content) else scene = content
        first = false
        compose.insets(compose.activity, navigation = 16, keyboard = keyboard, status = 30)
        surface(compose.activity.window.decorView)?.foreground = if (zoomed > 1f) Letter else Desktop
        if (zoomed > 1f) compose.onNodeWithTag("preview").performTouchInput {
            val here = Offset(width / 3f, height / 3f)
            pinch(here - Offset(20f, 0f), here - Offset(20f * zoomed, 0f), here + Offset(20f, 0f), here + Offset(20f * zoomed, 0f))
        }
        shots(name)
    }

    /** Every state of the small picture on a phone of [wide] dp. */
    private fun pages(wide: Int) {
        page("page-$wide-picture")
        page("page-$wide-connecting", phase = ScreenPhase.Connecting)
        page("page-$wide-tap", waiting = true)
        page("page-$wide-switched-off", phase = ScreenPhase.SwitchedOff)
        page("page-$wide-typing", keyboard = 290)
        page("page-$wide-typing-words", phase = ScreenPhase.SwitchedOff, keyboard = 290)
        page("page-$wide-upright", size = 720 to 1280)
        page("page-$wide-upright-typing", size = 720 to 1280, keyboard = 290)
        page("page-$wide-16-10", size = 1152 to 720)
        page("page-$wide-large-text", text = 1.5f)
    }

    // The owner's phone, and the most common narrow one.
    @Test
    @Config(qualifiers = "w384dp-h824dp-xhdpi")
    fun the_page_with_the_picture() = pages(384)

    @Test
    @Config(qualifiers = "w360dp-h780dp-xhdpi")
    fun the_page_with_the_picture_on_a_narrow_phone() = pages(360)

    @Test
    @Config(qualifiers = "w384dp-h824dp-xhdpi")
    fun the_picture_zoomed() {
        page("zoom-little", zoomed = 1.2f)
        page("zoom-picture", zoomed = 2.4f)
        page("zoom-most", zoomed = 6f)
        page("zoom-typing", zoomed = 2.4f, keyboard = 330)
        page("zoom-upright", zoomed = 2.4f, size = 720 to 1280)
        page("zoom-large-text", zoomed = 2.4f, text = 2f)
    }

    // Beside another app: the full screen button stands beside the picture.
    @Test
    @Config(qualifiers = "w384dp-h540dp-xhdpi")
    fun the_picture_zoomed_in_a_low_window() = page("zoom-low", zoomed = 2.4f)

    /** Every state of the page while the phone's keyboard is open. */
    private fun typing(name: String, keyboard: Int) {
        page("typing-$name-picture", keyboard = keyboard)
        page("typing-$name-trial", keyboard = keyboard, scale = trial)
        page("typing-$name-words", phase = ScreenPhase.SwitchedOff, keyboard = keyboard)
        page("typing-$name-without", keyboard = keyboard, page = toggled)
        page("typing-$name-text-130", keyboard = keyboard, text = 1.3f)
        page("typing-$name-text-200", keyboard = keyboard, text = 2f, page = toggled)
        page("typing-$name-no-keys", keyboard = keyboard, text = 1.3f, page = toggled, layout = PadLayout(hidden = setOf(PadRow.Keys)))
        val clicks = PadLayout(hidden = setOf(PadRow.Keys, PadRow.Modifiers))
        page("typing-$name-only-clicks", keyboard = keyboard, text = 2f, layout = clicks)
        val none = PadLayout(hidden = setOf(PadRow.Keys, PadRow.Modifiers, PadRow.Clicks))
        page("typing-$name-no-rows", keyboard = keyboard, layout = none)
        val moving = AirSettings(AirMove.Toggle)
        val mouse = AirMouse(FakeMotion()) { 0L }.apply { settings = moving; on = true; start() }
        page("typing-$name-air-picture", keyboard = keyboard, air = AirUi(mouse, true, moving))
        page("typing-$name-air", keyboard = keyboard, page = toggled, air = AirUi(mouse, true, moving))
    }

    @Test
    @Config(qualifiers = "w384dp-h824dp-xhdpi")
    fun typing_on_an_s23_ultra() = typing("384", 330)

    @Test
    @Config(qualifiers = "w360dp-h780dp-xhdpi")
    fun typing_on_a_narrow_phone() = typing("360", 290)

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    fun typing_on_a_low_phone() = page("typing-low", keyboard = 290)

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun typing_lying_down() {
        page("typing-lying", keyboard = 200)
        page("typing-lying-text-130", keyboard = 200, text = 1.3f, page = toggled)
    }

    // Beside another app, say.
    @Test
    @Config(qualifiers = "w412dp-h560dp-xhdpi")
    fun keys_preview_in_a_low_window() {
        show { KeysScreen(previewing, {}, preview = { pane() }) }
        shot("keys-preview-low")
    }

    @Test
    fun preview_switched_off() {
        show {
            WithBar(Tab.Keys) {
                KeysScreen(previewing, {}, preview = {
                    ScreenPane(PaneUi(ScreenUi(ScreenPhase.SwitchedOff), Quality.METERED), { _, _ -> }, {}, {})
                })
            }
        }
        shots("keys-preview-off")
    }

    @Test
    fun preview_settings() {
        show { Column(Modifier.padding(18.dp)) { PreviewSettings(Quality.WIFI, false, {}) } }
        shots("preview-settings")
    }

    // The narrowest common phone, with the four resolutions and large text.
    @Test
    @Config(qualifiers = "w360dp-h780dp-xhdpi")
    fun preview_settings_with_1440p() {
        var text by mutableStateOf(1f)
        show {
            sized(text) {
                Column(Modifier.padding(18.dp)) { PreviewSettings(Quality(1440, 30), false, {}, p1440 = true) }
            }
        }
        for (size in listOf(1f, 1.3f, 2f)) {
            text = size
            black = false
            shots("preview-settings-1440-${(size * 100).toInt()}")
        }
    }

    @Test
    fun preview_settings_with_scale() {
        show {
            Column(Modifier.padding(18.dp)) {
                PreviewSettings(Quality.WIFI, false, {}, trial.copy(undo = null))
            }
        }
        shot("preview-settings-scale")
    }

    /** The PC's resolution, in the preview's settings. */
    private fun resolution(name: String, size: PcSizeUi, text: Float = 1f, vararg open: String) {
        show {
            sized(text) {
                Column(Modifier.padding(18.dp)) {
                    PreviewSettings(Quality.WIFI, false, {}, trial.copy(undo = null), size = size)
                }
            }
        }
        open.forEach { compose.onNodeWithText(it).performClick() }
        shots(name)
    }

    private val sizes = PcSizes(
        listOf(
            ListedSize(PcSize(2560, 1440), saved = true, own = true),
            ListedSize(PcSize(1920, 1200)), ListedSize(PcSize(1920, 1080)), ListedSize(PcSize(1600, 900)),
            ListedSize(PcSize(1366, 768)), ListedSize(PcSize(1280, 1024)), ListedSize(PcSize(1280, 720)),
        ),
    )
    private val asSaved = PcSizeUi(true, PcSize(2560, 1440), sizes = sizes)
    private val chosen = asSaved.copy(now = PcSize(1920, 1080), chosen = PcSize(1920, 1080))

    @Test
    fun resolution_closed() = resolution("resolution-closed", asSaved)

    @Test
    fun resolution_open() = resolution("resolution-open", chosen, 1f, "1920 x 1080")

    @Test
    fun resolution_with_the_other_sizes() = resolution("resolution-others", asSaved, 1f, "2560 x 1440", "Other sizes")

    @Test
    fun resolution_without_a_list() =
        resolution("resolution-no-list", asSaved.copy(sizes = PcSizes(why = ShapeNow.Failed)), 1f, "2560 x 1440")

    // Windows has another size than the monitor's own.
    @Test
    fun resolution_with_another_saved() = resolution(
        "resolution-another",
        PcSizeUi(true, PcSize(1920, 1080), sizes = PcSizes(sizes.list.map { it.copy(saved = it.size.height == 1080) })),
        1f, "1920 x 1080",
    )

    @Test
    fun resolution_under_match_phone() =
        resolution("resolution-matched", asSaved.copy(now = PcSize(3088, 1440), matched = true))

    @Test
    fun resolution_switched_off() = resolution("resolution-off", asSaved.copy(can = false, sizes = null))

    @Test
    fun resolution_refused() =
        resolution("resolution-refused", asSaved.copy(chosen = PcSize(1920, 1080), why = WhySize.Busy), 1f, "2560 x 1440")

    @Test
    @Config(qualifiers = "w360dp-h780dp-xhdpi")
    fun resolution_in_large_text() = resolution("resolution-large", chosen, 2f, "1920 x 1080")

    @Test
    fun a_scale_on_trial() {
        show {
            WithBar(Tab.Keys) {
                KeysScreen(previewing, {}, preview = {
                    val info = ScreenInfo(listOf(PcScreen(0, "Screen 1", true)), 0, 1280, 720)
                    val ui = ScreenUi(ScreenPhase.Showing, info)
                    ScreenPane(PaneUi(ui, Quality.WIFI, scale = trial), { _, _ -> }, {}, {})
                })
            }
        }
        shot("keys-preview-scale-trial")
    }

    private fun surface(view: View): SurfaceView? = view as? SurfaceView
        ?: (view as? ViewGroup)?.let { group -> (0 until group.childCount).firstNotNullOfOrNull { surface(group.getChildAt(it)) } }

    /** A window that nearly touches the edges of the PC's screen, and its taskbar. */
    private object Desktop : Drawable() {
        override fun draw(canvas: Canvas) {
            val paint = Paint()
            fun box(color: Long, left: Float, top: Float, right: Float, bottom: Float) {
                paint.color = color.toInt()
                val (wide, high) = bounds.width() to bounds.height()
                canvas.drawRect(left * wide, top * high, right * wide, bottom * high, paint)
            }
            box(0xFF2C6E85, 0f, 0f, 1f, 1f)
            box(0xFFFFFFFF, 0.02f, 0.03f, 0.98f, 0.9f)
            box(0xFFE4E9F2, 0.02f, 0.03f, 0.98f, 0.08f)
            box(0xFFE4E9F2, 0f, 0.94f, 1f, 1f)
            for (i in 0..4) box(0xFF8B7CFF, 0.44f + i * 0.025f, 0.955f, 0.455f + i * 0.025f, 0.985f)
        }

        override fun setAlpha(alpha: Int) = Unit
        override fun setColorFilter(filter: ColorFilter?) = Unit
        @Deprecated("Deprecated in Java")
        override fun getOpacity() = PixelFormat.OPAQUE
    }

    /** The same with a page of writing, to see what of it is shown, and how large. */
    private object Letter : Drawable() {
        override fun draw(canvas: Canvas) {
            Desktop.bounds = bounds
            Desktop.draw(canvas)
            val paint = Paint(Paint.ANTI_ALIAS_FLAG)
            val (wide, high) = bounds.width() to bounds.height()
            paint.textSize = minOf(wide, high) / 16f
            for (line in 1..11) {
                paint.color = if (line % 4 == 1) 0xFF5B4BDF.toInt() else 0xFF20242C.toInt()
                canvas.drawText("$line. Notes on the enlarged picture", 0.05f * wide, (0.09f + line * 0.07f) * high, paint)
            }
        }

        override fun setAlpha(alpha: Int) = Unit
        override fun setColorFilter(filter: ColorFilter?) = Unit
        @Deprecated("Deprecated in Java")
        override fun getOpacity() = PixelFormat.OPAQUE
    }

    private fun full(
        name: String,
        touch: Boolean,
        menu: Boolean,
        match: MatchUi = MatchUi(can = true),
        size: Pair<Int, Int> = 1280 to 720,
        text: Float = 1f,
        screens: List<PcScreen> = listOf(PcScreen(0, "Main screen", true), PcScreen(1, "TV", false)),
        pointer: Pair<Float, Float> = 0.5f to 0.5f,
        adminWindows: Boolean = false,
        act: () -> Unit = {},
    ) {
        val ui = ScreenUi(ScreenPhase.Showing, ScreenInfo(screens, 0, size.first, size.second), pointer)
        show { sized(text) { FullScreenContent(PaneUi(ui, Quality.WIFI, adminWindows = adminWindows), touch, { _, _ -> }, FullActions(), menu, match) } }
        // There is no video here: something to see where it is.
        if (match.can != null) surface(compose.activity.window.decorView)!!.foreground = Desktop
        act()
        if (adminWindows) shots(name) else shot(name)
    }

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun full_screen_admin() = full("full-screen-admin", touch = false, menu = false, adminWindows = true)

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun full_screen_admin_menu() = full("full-screen-admin-menu", touch = true, menu = true, adminWindows = true)

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun full_screen_admin_on_the_picture() =
        full("full-screen-admin-match", touch = false, menu = false, matched, phone, adminWindows = true)

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun full_screen() = full("full-screen", touch = false, menu = false)

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun full_screen_menu() = full("full-screen-menu", touch = true, menu = true)

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun full_screen_menu_with_large_text() = full("full-screen-menu-large", touch = true, menu = true, text = 2f)

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun full_screen_menu_with_many_screens() {
        val five = (0..4).map { PcScreen(it, if (it == 0) "Main screen" else "Screen ${it + 1}", it == 0) }
        full("full-screen-menu-many", touch = false, menu = true, screens = five)
    }

    private val matched = MatchUi(can = true, on = true)

    /** What a monitor of 2560 by 1194 sends in 1080 lines. */
    private val phone = 2314 to 1080

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun full_screen_match() = full("full-screen-match", touch = false, menu = false, matched, phone)

    /** After three seconds the buttons are no more than hinted at. */
    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun full_screen_match_faded() = full("full-screen-match-faded", touch = false, menu = false, matched, phone) {
        compose.mainClock.advanceTimeBy(4_000)
    }

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun full_screen_match_menu() = full("full-screen-match-menu", touch = false, menu = true, matched, phone)

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun full_screen_match_trial() =
        full("full-screen-match-trial", touch = false, menu = false, matched.copy(trial = 12), phone)

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun full_screen_match_trial_with_large_text() =
        full("full-screen-match-trial-large", touch = false, menu = false, matched.copy(trial = 12), phone, text = 2f)

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun full_screen_match_busy() =
        full("full-screen-match-busy", touch = false, menu = false, MatchUi(can = true, why = WhyFit.Busy))

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun full_screen_match_busy_menu() =
        full("full-screen-match-busy-menu", touch = false, menu = true, MatchUi(can = true, why = WhyFit.Busy))

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun full_screen_match_switched_off() =
        full("full-screen-match-off", touch = false, menu = true, MatchUi(can = false))

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun full_screen_menu_of_a_pc_that_cannot() = full("full-screen-menu-fit", touch = false, menu = true, MatchUi())

    @Test
    fun keys_toggles() {
        val mods = mapOf(PcModifier.Ctrl to Latch.Once, PcModifier.Alt to Latch.Locked)
        show {
            WithBar(Tab.Keys) { KeysScreen(KeysUi("My-PC", enabled = true, modifiers = true, mods = mods), {}) }
        }
        shots("keys-toggles")
    }

    private val toggled = KeysUi(
        "My-PC", enabled = true, modifiers = true,
        mods = mapOf(PcModifier.Ctrl to Latch.Once, PcModifier.Alt to Latch.Locked),
    )

    @Test
    fun keys_toggles_with_large_text() {
        show {
            val density = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(density.density, fontScale = 2f)) {
                WithBar(Tab.Keys) { KeysScreen(toggled, {}) }
            }
        }
        shot("keys-toggles-large")
    }

    // Beside another app, say.
    @Test
    @Config(qualifiers = "w412dp-h560dp-xhdpi")
    fun keys_in_a_low_window() {
        show { KeysScreen(toggled, {}) }
        shot("keys-low")
    }

    @Test
    fun keys_blocked() {
        show {
            WithBar(Tab.Keys) {
                KeysScreen(KeysUi("My-PC", enabled = true, blocked = Blocked.AdminWindow), {})
            }
        }
        shot("keys-blocked")
    }

    @Test
    fun keys_old_pc() {
        show { WithBar(Tab.Keys) { KeysScreen(KeysUi("My-PC", enabled = false, needsUpdate = true), {}) } }
        shot("keys-update")
    }

    private val mine = PadSettings(
        PadLayout(
            listOf(PadRow.Keys, PadRow.Pad, PadRow.Keyboard, PadRow.Clicks, PadRow.Modifiers),
            hidden = setOf(PadRow.Modifiers), padHeight = 400, strip = Strip.Left,
        ),
    )

    @Test
    fun keys_rearranged() {
        show { WithBar(Tab.Keys) { KeysScreen(KeysUi("My-PC", enabled = true, modifiers = true), {}, settings = mine) } }
        shot("keys-rearranged")
    }

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun keys_rearranged_lying_down() {
        show { KeysScreen(KeysUi("My-PC", enabled = true, modifiers = true), {}, settings = mine) }
        shot("keys-rearranged-land")
    }

    private fun tuning(name: String, ui: KeysUi = previewing, text: Float = 1f, percent: Int = 120) {
        show {
            val density = LocalDensity.current.density
            CompositionLocalProvider(LocalDensity provides Density(density, text)) {
                WithBar(Tab.Keys) {
                    KeysScreen(
                        ui, {}, tuning = true, preview = { inline -> if (inline) pane() },
                        settings = PadSettings(sensitivity = percent, smooth = true),
                    )
                }
            }
        }
        shot(name)
    }

    @Test
    fun keys_tuning() = tuning("keys-tuning")

    @Test
    @Config(qualifiers = "w384dp-h824dp-xhdpi")
    fun keys_tuning_as_fast_as_it_goes() = tuning("keys-tuning-most", percent = 400)

    @Test
    fun keys_tuning_with_large_text() = tuning("keys-tuning-large", text = 2f)

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun keys_tuning_lying_down() = tuning("keys-tuning-land")

    @Test
    fun keys_tuning_with_an_old_pc() = tuning("keys-tuning-old-pc", previewing.copy(oldForSmooth = true))

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    fun keys_tuning_on_a_small_phone() = tuning("keys-tuning-small")

    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    fun keys_tuning_on_a_narrow_phone() = tuning("keys-tuning-narrow", previewing.copy(enabled = false), text = 2f)

    private fun arrange(name: String, layout: PadLayout = PadLayout(), text: Float = 1f, before: () -> Unit = {}) {
        show { sized(text) { ArrangeScreen(layout, 613f, {}, {}) } }
        before()
        shot(name)
    }

    @Test
    fun arrange() = arrange("arrange")

    @Test
    fun arrange_changed() = arrange("arrange-changed", mine.layout)

    @Test
    fun arrange_with_large_text() = arrange("arrange-large", text = 2f)

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun arrange_lying_down() = arrange("arrange-land")

    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    fun arrange_on_a_narrow_phone() = arrange("arrange-narrow", text = 2f)

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    fun arrange_on_a_small_phone() = arrange("arrange-small")

    private fun lifted(name: String, row: PadRow, by: Int) =
        arrange(name, PadLayout(hidden = setOf(PadRow.Keys), padHeight = 300)) {
            compose.onNodeWithTag("grip ${row.id}").performTouchInput {
                down(center)
                moveBy(Offset(0f, by.dp.toPx()))
            }
        }

    @Test
    fun arrange_dragging() = lifted("arrange-dragging", PadRow.Modifiers, -63)

    @Test
    fun arrange_dragging_the_area() = lifted("arrange-dragging-area", PadRow.Pad, 90)

    @Test
    fun find() {
        show { RingScreen("My-PC", {}) }
        shots("find")
    }

    @Test
    fun widget_confirm() {
        show {
            Box(Modifier.fillMaxSize(), contentAlignment = androidx.compose.ui.Alignment.Center) {
                ConfirmCard(
                    app.tether.phone.ui.home.confirmationFor(app.tether.phone.link.Command.Restart, "My-PC")!!,
                    {}, {},
                )
            }
        }
        shots("widget-confirm")
    }

    private fun widget(name: String, phase: Phase, state: PcState?, buttons: List<WidgetButton> = WidgetButtons.DEFAULT) {
        RuntimeEnvironment.setQualifiers(if (dark) "+night" else "+notnight")
        val activity = compose.activity
        compose.runOnUiThread {
            val density = activity.resources.displayMetrics.density
            val frame = FrameLayout(activity)
            val model = WidgetModel(true, "My-PC", phase, state, buttons, ThemeChoice.System)
            val view = widgetViews(activity, model).apply(activity, frame)
            activity.setContentView(
                frame.apply {
                    addView(view, FrameLayout.LayoutParams((380 * density).toInt(), (140 * density).toInt()))
                },
            )
        }
        compose.waitForIdle()
        compose.runOnUiThread {
            val frame = activity.findViewById<FrameLayout>(android.R.id.content).getChildAt(0) as FrameLayout
            frame.getChildAt(0).captureRoboImage(file(name))
        }
    }

    /** The running notice in Android's own frame, on a phone of 384 and of 360 dp. */
    private fun notice(name: String, wide: Int, open: Boolean, vararg shown: Pair<android.app.Notification, Float>) {
        val activity = compose.activity
        compose.runOnUiThread {
            val density = activity.resources.displayMetrics.density
            fun px(dp: Int) = (dp * density).toInt()
            val list = android.widget.LinearLayout(activity).apply {
                orientation = android.widget.LinearLayout.VERTICAL
                setBackgroundColor(if (dark) 0xFF000000.toInt() else 0xFFC9CDD8.toInt())
                setPadding(px(12), px(12), px(12), px(2))
            }
            for ((notification, text) in shown) {
                val view = noticeView(activity.application, notification, open, night = dark, text = text, wide = wide - 24)
                view.background = android.graphics.drawable.GradientDrawable().apply {
                    setColor(if (dark) 0xFF26272B.toInt() else 0xFFFCFCFF.toInt())
                    cornerRadius = 24 * density
                }
                list.addView(view, android.widget.LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = px(10) })
            }
            activity.setContentView(
                FrameLayout(activity).apply { addView(list, FrameLayout.LayoutParams(px(wide), -2)) },
            )
        }
        compose.waitForIdle()
        compose.runOnUiThread {
            val frame = activity.findViewById<FrameLayout>(android.R.id.content).getChildAt(0) as FrameLayout
            frame.getChildAt(0).captureRoboImage(file(name))
        }
    }

    private fun notices(wide: Int) {
        val notices = app.tether.phone.clip.Notices(compose.activity)
        fun one(status: SyncStatus, sound: Boolean?, locked: Boolean = false, swipe: Boolean = false, text: Float = 1f) =
            notices.service(status, sound, locked, swipe) to text
        val (synced, waiting) = SyncStatus.Synced to SyncStatus.Waiting
        notice(
            "notice-folded-$wide", wide, open = false,
            one(synced, true), one(synced, false), one(waiting, null), one(synced, true, locked = true),
            one(synced, true, swipe = true), one(waiting, null, swipe = true),
        )
        notice(
            "notice-locked-$wide", wide, open = false,
            one(synced, true, locked = true), one(synced, true, locked = true, swipe = true),
            one(synced, true, locked = true, swipe = true, text = 1.3f), one(synced, true, locked = true, swipe = true, text = 2f),
        )
        notice(
            "notice-locked-unfolded-$wide", wide, open = true,
            one(synced, true, locked = true, swipe = true), one(synced, true, locked = true, swipe = true, text = 1.3f),
        )
        notice(
            "notice-folded-more-$wide", wide, open = false,
            one(SyncStatus.NotPaired, null), one(SyncStatus.OffOnPc, true), one(SyncStatus.NoLocalNetwork, null),
            one(synced, true, text = 1.3f), one(synced, true, swipe = true, text = 1.3f), one(synced, true, text = 2f),
        )
        notice(
            "notice-unfolded-$wide", wide, open = true,
            one(synced, true), one(waiting, null), one(synced, true, swipe = true),
            one(SyncStatus.NotPaired, null, text = 1.3f),
        )
    }

    @Test
    @Config(qualifiers = "w384dp-h824dp-xhdpi")
    fun running_notice() = notices(384)

    @Test
    @Config(qualifiers = "w360dp-h780dp-xhdpi")
    fun running_notice_on_a_narrow_phone() = notices(360)

    /** The 1×1 and 2×1 widgets at about the size of a cell of a Galaxy home screen. */
    private fun small(name: String, fontScale: Float = 1f) {
        RuntimeEnvironment.setQualifiers(if (dark) "+night" else "+notnight")
        RuntimeEnvironment.setFontScale(fontScale)
        val activity = compose.activity
        compose.runOnUiThread {
            val density = activity.resources.displayMetrics.density
            fun px(dp: Int) = (dp * density).toInt()
            val rows = android.widget.LinearLayout(activity).apply {
                orientation = android.widget.LinearLayout.VERTICAL
                setBackgroundColor(if (dark) 0xFF3A3F52.toInt() else 0xFF9AA3BD.toInt())
                setPadding(px(8), px(8), px(8), px(8))
            }
            val scenes = listOf(
                Triple(Phase.Online, null, listOf(WidgetButton.Lock, WidgetButton.TvMode)),
                Triple(Phase.Off, null, listOf(WidgetButton.Wake, WidgetButton.Sleep)),
                Triple(Phase.Online, "Done", listOf(WidgetButton.ShutDown, WidgetButton.Restart)),
                Triple(Phase.NoNetwork, null, listOf(WidgetButton.PhoneSound, WidgetButton.PlayPause)),
                Triple(Phase.Online, "Can't reach PC", listOf(WidgetButton.Lights, WidgetButton.Mute)),
                Triple(Phase.Online, null, listOf(WidgetButton.Black, WidgetButton.Sleep)),
            )
            scenes.forEach { (phase, note, buttons) ->
                val model = WidgetModel(true, "My-PC", phase, SampleState.copy(tvMode = true, black = true), buttons, ThemeChoice.System, note)
                val row = android.widget.LinearLayout(activity)
                listOf(SmallKind.One to 76, SmallKind.Two to 164).forEach { (kind, width) ->
                    val frame = FrameLayout(activity)
                    frame.addView(smallViews(activity, model, kind, 1, SmallRoom.Status).apply(activity, frame))
                    row.addView(frame, android.widget.LinearLayout.LayoutParams(px(width), px(98)).apply { marginEnd = px(10) })
                }
                rows.addView(row, android.widget.LinearLayout.LayoutParams(-2, -2).apply { bottomMargin = px(10) })
            }
            activity.setContentView(
                FrameLayout(activity).apply { addView(rows, FrameLayout.LayoutParams(px(266), px(664))) },
            )
        }
        compose.waitForIdle()
        compose.runOnUiThread {
            val frame = activity.findViewById<FrameLayout>(android.R.id.content).getChildAt(0) as FrameLayout
            frame.getChildAt(0).captureRoboImage(file(name))
        }
    }

    @Test
    fun widget_small() = small("widget-small")

    @Test
    fun widget_small_large_text() = small("widget-small-large-text", 1.5f)

    @Test
    fun widget_pick() {
        show {
            Box(Modifier.fillMaxSize(), contentAlignment = androidx.compose.ui.Alignment.Center) {
                PickCard(SmallKind.Two, listOf(WidgetButton.Wake, WidgetButton.Sleep), "Save", {}, {})
            }
        }
        shot("widget-pick")
    }

    @Test
    fun noticer_setup() {
        show {
            Column {
                SyncSetup(Allowed.copy(logsFlowing = false), SetupActions(), folding = false)
                CopyCheckTile(CopyCheck(noticing = true, lastWindow = 0, lastSent = 0, lastWindowSent = 0), {}, {})
                CopyCheckTile(CopyCheck(), {}, {})
            }
        }
        shot("noticer")
    }

    @Test
    fun widget_settings() {
        show {
            Column {
                SmallWidgetTile(
                    listOf(
                        PlacedSmall(1, SmallKind.One, listOf(WidgetButton.Lock)),
                        PlacedSmall(2, SmallKind.Two, listOf(WidgetButton.Wake, WidgetButton.Sleep)),
                    ),
                    { _, _ -> true }, { _, _ -> },
                )
            }
        }
        shot("widget-settings")
    }

    @Test
    fun widget_on() = widget("widget-on", Phase.Online, SampleState.copy(tvMode = true))

    @Test
    fun widget_off() = widget("widget-off", Phase.Off, SampleState)

    @Test
    fun widget_black_screens() {
        val buttons = listOf(WidgetButton.Wake, WidgetButton.Sleep, WidgetButton.ShutDown, WidgetButton.Black, WidgetButton.Mute)
        widget("widget-black-off", Phase.Online, SampleState.copy(black = false), buttons)
    }

    @Test
    fun widget_black_screens_on() {
        val buttons = listOf(WidgetButton.Wake, WidgetButton.Sleep, WidgetButton.ShutDown, WidgetButton.Black, WidgetButton.Mute)
        widget("widget-black-on", Phase.Online, SampleState.copy(black = true), buttons)
    }

    @Test
    fun widget_other_buttons() = widget(
        "widget-other", Phase.Online, SampleState.copy(phoneAudioPaused = true),
        listOf(WidgetButton.Lock, WidgetButton.Restart, WidgetButton.ShutDown, WidgetButton.PlayPause, WidgetButton.PhoneSound),
    )
}
