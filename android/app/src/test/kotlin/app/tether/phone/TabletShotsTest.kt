package app.tether.phone

import android.os.Looper
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.unit.Density
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcRepository
import app.tether.phone.link.Phase
import app.tether.phone.ui.AppRoot
import app.tether.phone.ui.BarPc
import app.tether.phone.ui.LocalRoom
import app.tether.phone.ui.Tab
import app.tether.phone.ui.ThisDevice
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.home.StatusDot
import app.tether.phone.ui.stats.StatsScreen
import app.tether.phone.ui.stats.StatsUi
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LightColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.GraphicsMode
import java.util.Locale
import java.util.TimeZone

/** The whole app between Android's bars, at every size of the design. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class TabletShotsTest(private val size: String) {
    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun sizes() = listOf(
            "384x824", "412x915", "824x384", "960x600", "600x960", "1024x768", "768x1024",
            "1318x824", "824x1318", "1400x876", "1480x924", "654x824", "694x876", "800x780",
        )

        private val themes = mapOf("dark" to DarkColors, "light" to LightColors, "black" to BlackColors)
    }

    private val compose = createAndroidComposeRule<ComponentActivity>()

    // Before the activity is there: it begins with this window.
    @get:Rule val rules: RuleChain = RuleChain.outerRule(object : ExternalResource() {
        override fun before() {
            val (wide, high) = size.split("x").map { it.toInt() }
            RuntimeEnvironment.setQualifiers("w${wide}dp-h${high}dp-${if (wide > high) "land" else "port"}-xhdpi")
            app.run { onConfigurationChanged(resources.configuration) }
            Settings.Global.putString(app.contentResolver, Settings.Global.DEVICE_NAME, "My ${ThisDevice.word}")
            app.pairedWith()
        }
    }).around(compose)

    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private var colors by mutableStateOf(DarkColors)
    private var text by mutableStateOf(1f)
    private var stats by mutableStateOf(false)
    private var link = SampleState.copy(apps = true, input = true, modifiers = true, middle = true).let { LinkUi(Phase.Online, "My-PC", it, it) }

    @Before
    fun shown() {
        Locale.setDefault(Locale.UK)
        TimeZone.setDefault(TimeZone.getTimeZone("UTC"))
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, text)) {
                TetherTheme(colors) { if (stats) Stats() else AppRoot(app, FakeClipboard(), FakeCheck(available = true)) }
            }
        }
        says()
        compose.insets(compose.activity, navigation = 24, status = 24)
    }

    @Suppress("UNCHECKED_CAST")
    private fun says() {
        val ui = PcRepository::class.java.getDeclaredField("_ui").apply { isAccessible = true }
            .get(app.repository) as MutableStateFlow<LinkUi>
        ui.value = link
        compose.waitForIdle()
    }

    @Composable
    private fun Stats() {
        val above = WindowInsetsSides.Horizontal + WindowInsetsSides.Top
        val sides = if (LocalRoom.current.rail) above + WindowInsetsSides.Bottom else above
        Box(Modifier.fillMaxSize().background(LocalColors.current.window).windowInsetsPadding(WindowInsets.safeDrawing.only(sides))) {
            WithBottomBar(Tab.Stats, {}, pc = BarPc("My-PC", "On", StatusDot.Ok)) {
                val now = StatsUi(SampleRigs.calm, 14 * 3_600_000L + 5 * 60_000L, true, history = SampleRigs.minute(SampleRigs.calm))
                StatsScreen(now, online = true, needsUpdate = false)
            }
        }
    }

    private fun open(tab: Tab) {
        compose.onNode(hasText(tab.label) and isSelectable()).performSemanticsAction(SemanticsActions.OnClick)
        says()
    }

    private fun shot(name: String, theme: String = "dark") {
        colors = themes.getValue(theme)
        says()
        captureScreenRoboImage("${System.getProperty("tether.shots")}/room-$size-$name-$theme.png")
    }

    @Test
    fun every_page() {
        for (theme in themes.keys) shot("home", theme)
        open(Tab.Keys)
        for (theme in themes.keys) shot("keys", theme)
        open(Tab.Clipboard)
        shot("clipboard")
        open(Tab.Settings)
        shot("settings")
        compose.onNode(hasScrollAction() and hasAnyDescendant(hasText("Remove this PC")))
            .performSemanticsAction(SemanticsActions.ScrollBy) { val _ = it(0f, 9_000f) }
        shot("settings-end")
        stats = true
        compose.waitForIdle()
        compose.insets(compose.activity, navigation = 24, status = 24)
        shot("stats")
    }

    @Test
    fun home_with_large_text_and_its_end() {
        text = 2f
        shot("home-200")
        text = 1f
        compose.waitForIdle()
        compose.onNode(hasScrollAction() and hasAnyDescendant(hasText("Start timer")))
            .performSemanticsAction(SemanticsActions.ScrollBy) { val _ = it(0f, 9_000f) }
        shot("home-end")
    }

    /** The keyboard: the bar at the side stays and is shorter, the one below makes room. */
    @Test
    fun with_the_keyboard_up() {
        open(Tab.Keys)
        val keyboard = if (size.substringAfter("x").toInt() < 480) 200 else 320
        compose.insets(compose.activity, navigation = 24, status = 24, keyboard = keyboard)
        shot("keys-typing")
        compose.insets(compose.activity, navigation = 24, status = 24)
        open(Tab.Settings)
        compose.insets(compose.activity, navigation = 24, status = 24, keyboard = keyboard)
        shot("settings-typing")
    }

    /** A name of two lines, and a state that is more than one word. */
    @Test
    fun a_long_name_and_a_pc_that_is_off() {
        link = LinkUi(Phase.Off, "My-PC-With-A-Long-Name", null, link.state)
        shot("home-off")
        text = 2f
        shot("home-off-200")
    }

    @Test
    fun editing_home() {
        open(Tab.Settings)
        compose.onNode(hasText("Edit Home") and hasClickAction()).performSemanticsAction(SemanticsActions.OnClick)
        shot("home-edit")
    }

    @Test
    fun without_a_pc() {
        compose.runOnUiThread { app.removePc() }
        compose.waitUntil(5_000) {
            shadowOf(Looper.getMainLooper()).idle()
            app.pcs.current.value == null
        }
        compose.waitForIdle()
        captureScreenRoboImage("${System.getProperty("tether.shots")}/room-$size-pairing-dark.png")
    }
}
