package app.tether.phone

import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.tether.phone.data.ThemeChoice
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Mic
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.link.TimerAction
import app.tether.phone.link.TimerState
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.home.EditHomeScreen
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeBox
import app.tether.phone.ui.home.HomeLayout
import app.tether.phone.ui.home.HomeLayouts
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.settings.SettingsActions
import app.tether.phone.ui.settings.SettingsScreen
import app.tether.phone.ui.settings.SettingsUi
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LightColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherColors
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

private const val PHONE = "w412dp-h915dp-xhdpi"
private const val TURNED = "w823dp-h384dp-land-xhdpi"
private const val TABLET = "w1318dp-h824dp-xhdpi"

/** Pictures of Home arranged in other ways, and of "Edit Home". */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class HomeEditShotsTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val full = SampleState.copy(apps = true, gamepad = true, mixer = true, mic = Mic(80, false))

    private var text by mutableStateOf(1f)
    private var rtl by mutableStateOf(false)
    private var colors: TetherColors by mutableStateOf(DarkColors)
    private var pc by mutableStateOf<PcState?>(full)
    private var layouts by mutableStateOf(HomeLayouts())
    private var page by mutableStateOf("home")
    private var round by mutableStateOf(0)

    @Composable
    private fun Page() {
        val state = pc
        val ui = homeUi(LinkUi(if (state == null) Phase.Off else Phase.Online, "My-PC", state, state ?: full))
        val wall = { 14 * 3_600_000L + 5 * 60_000L + 108_000L }
        when (page) {
            "edit" -> EditHomeScreen(ui, layouts, { layouts = layouts.with(it) }, {}, phoneName = "Galaxy S23 Ultra", wallTime = wall)
            "settings" -> WithBottomBar(Tab.Settings, {}) {
                SettingsScreen(
                    SettingsUi(
                        ThemeChoice.Dark, emptyList(), "My-PC", Phase.Online, null, "0.0.0", localNetworkMissing = false,
                        access = Allowed, wideSound = layouts.one.isWide(HomeBox.Sound),
                    ),
                    SettingsActions(),
                )
            }
            else -> WithBottomBar(Tab.Home, {}) {
                HomeScreen(ui, HomeActions(), phoneName = "Galaxy S23 Ultra", wallTime = wall, layouts = layouts)
            }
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

    private fun take(name: String, page: String = this.page, themes: String = "dark light", then: () -> Unit = {}) {
        for (theme in themes.split(' ')) {
            colors = mapOf("dark" to DarkColors, "black" to BlackColors, "light" to LightColors).getValue(theme)
            this.page = page
            round++
            compose.waitForIdle()
            then()
            compose.waitForIdle()
            captureScreenRoboImage("${System.getProperty("tether.shots")}/$name-$theme.png")
        }
    }

    private fun HomeLayout.with(box: HomeBox, wide: Boolean) = resized(box, wide)
    private fun HomeLayout.without(vararg boxes: HomeBox) = boxes.fold(this) { it, box -> it.removed(box) }

    /** "Home 7": only what is used. */
    private val less = HomeLayouts(
        HomeLayout.decode(
            "sound=wide,output=wide,projection=small,lights=small,power=wide,-tv=small,-timer=wide,-phone=wide,-apps=small,-gamepad=small",
            HomeLayout.ONE,
        ),
        HomeLayout.TWO.without(HomeBox.TvMode, HomeBox.Timer).with(HomeBox.Projection, true),
    )

    /** "Home 4": made one's own. */
    private val mine = HomeLayouts(
        HomeLayout.decode(
            "sound=wide,lights=small,tv=small,output=wide,projection=small,timer=small,power=wide,phone=small,apps=small,gamepad=small",
            HomeLayout.ONE,
        ),
        HomeLayout.TWO.with(HomeBox.Sound, true).with(HomeBox.Power, false).with(HomeBox.Timer, false),
    )
    private val small = HomeLayouts(HomeBox.entries.fold(HomeLayout.ONE) { it, box -> it.resized(box, false) })

    private fun hold(tag: String, x: Dp, y: Dp) {
        compose.onNodeWithTag(tag).performTouchInput { down(center) }
        compose.onRoot().performTouchInput { repeat(10) { moveBy(Offset(x.toPx() / 10, y.toPx() / 10)) } }
    }

    private fun letGo() {
        compose.onRoot().performTouchInput { up() }
        compose.waitForIdle()
    }

    @Test
    @Config(qualifiers = PHONE)
    fun on_a_phone() {
        start()
        take("phone-edit", "edit", "dark light black")
        layouts = mine
        take("phone-mine", "home", "dark light black")
        layouts = less
        take("phone-less", "home")
        take("phone-less-edit", "edit", "dark light black")
        layouts = small
        take("phone-small", "home", "dark light black")
        take("phone-small-edit", "edit")
        pc = full.copy(timer = TimerState(TimerAction.Sleep, 3600, 3492), tvMode = true, mic = Mic(80, true))
        take("phone-small-timer", "home")
        take("phone-small-timer-open", "home") { compose.onNodeWithTag("small Sleeping in").performClick() }
        pc = full
        take("phone-small-timer-choose", "home") { compose.onNodeWithTag("small Timer").performClick() }
        take("phone-small-projection", "home") { compose.onNodeWithTag("small Projection").performClick() }
        pc = null
        take("phone-small-off", "home")
        layouts = mine
        take("phone-mine-off", "home")
        pc = full
        layouts = HomeLayouts(HomeLayout.ONE.without(*HomeBox.entries.toTypedArray()))
        take("phone-none", "home")
        take("phone-none-edit", "edit")
        layouts = mine
        take("phone-settings", "settings", "dark light black")
    }

    @Test
    @Config(qualifiers = PHONE)
    fun a_box_on_its_way() {
        start()
        layouts = HomeLayouts(mine.one.moved(HomeBox.Sound, 1, app.tether.phone.ui.home.Sight())!!)
        for (theme in listOf("dark", "light", "black")) take("phone-moving", "edit", theme) {
            hold("grip sound", 6.dp, (-40).dp)
        }.also { letGo() }
        layouts = HomeLayouts()
        take("phone-moving-small", "edit", "dark") { hold("grip output", (-30).dp, 330.dp) }
        letGo()
    }

    @Test
    @Config(qualifiers = PHONE)
    fun large_and_from_the_right() {
        text = 2f
        start()
        take("phone-large-edit", "edit", "dark")
        layouts = small
        take("phone-large-small", "home", "dark")
        take("phone-large-small-edit", "edit", "dark")
        layouts = less
        take("phone-large-less-edit", "edit", "light")
        layouts = mine
        take("phone-large-mine", "home", "dark")
        take("phone-large-settings", "settings", "dark")
        text = 1f
        rtl = true
        take("phone-rtl-edit", "edit", "dark")
        take("phone-rtl-mine", "home", "dark")
    }

    @Test
    @Config(qualifiers = "w360dp-h740dp-xhdpi")
    fun on_a_narrow_phone() {
        start()
        take("narrow-edit", "edit", "dark")
        layouts = small
        take("narrow-small", "home", "dark")
        take("narrow-small-edit", "edit", "dark")
        text = 1.3f
        take("narrow-small-13", "home", "dark")
        take("narrow-small-edit-13", "edit", "dark")
    }

    private fun wide(name: String) {
        start()
        take("$name-home", "home", "dark light black")
        take("$name-edit", "edit", "dark light black")
        layouts = less
        take("$name-less-edit", "edit")
        layouts = mine
        take("$name-mine", "home")
        layouts = HomeLayouts()
        for (theme in listOf("dark", "light")) take("$name-moving", "edit", theme) {
            hold("grip power", 420.dp, 60.dp)
        }.also { letGo() }
        text = 2f
        layouts = HomeLayouts()
        take("$name-large", "home", "dark")
        take("$name-large-edit", "edit", "dark")
    }

    @Test @Config(qualifiers = TABLET) fun on_a_tablet() = wide("tablet")

    @Test @Config(qualifiers = TURNED) fun on_a_phone_on_its_side() = wide("turned")

    @Test
    @Config(qualifiers = "w824dp-h1318dp-xhdpi")
    fun on_a_tablet_upright() {
        start()
        take("upright-home", "home", "dark")
        take("upright-edit", "edit", "dark")
    }
}
