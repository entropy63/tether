package app.tether.phone

import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.tether.phone.apps.AppsUi
import app.tether.phone.data.ThemeChoice
import app.tether.phone.input.AirMouse
import app.tether.phone.input.AirSettings
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcStats
import app.tether.phone.link.Phase
import app.tether.phone.link.Usage
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.apps.AppsActions
import app.tether.phone.ui.apps.AppsScreen
import app.tether.phone.ui.apps.Reach
import app.tether.phone.ui.clip.ClipboardTab
import app.tether.phone.ui.clip.HistoryLock
import app.tether.phone.ui.clip.SetupActions
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.keys.AirUi
import app.tether.phone.ui.keys.ArrangeScreen
import app.tether.phone.ui.keys.KeysActions
import app.tether.phone.ui.keys.KeysScreen
import app.tether.phone.ui.keys.KeysUi
import app.tether.phone.ui.keys.PadLayout
import app.tether.phone.ui.keys.TuneActions
import app.tether.phone.ui.settings.SettingsActions
import app.tether.phone.ui.settings.SettingsScreen
import app.tether.phone.ui.settings.SettingsUi
import app.tether.phone.ui.stats.StatsScreen
import app.tether.phone.ui.stats.StatsUi
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme
import app.tether.phone.widget.WidgetButtons
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The top of every page: the same title, in the same place, and buttons that are smaller than what they take of a finger. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w384dp-h824dp-xhdpi")
class HeaderTest {
    private enum class Page(val title: String) {
        Home("My-PC"), Clipboard("Clipboard"), Keys("Keys"), Stats("Stats"), Settings("Settings"),
        Apps("Open an app"), Arrange("Arrange"),
    }

    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private var page by mutableStateOf(Page.Home)
    private var text by mutableFloatStateOf(1f)
    private var dark by mutableStateOf(true)
    private val pressed = mutableListOf<String>()
    private val mouse = AirMouse(FakeMotion()) { 0 }

    @Composable
    private fun Shown() = when (page) {
        Page.Home -> HomeScreen(homeUi(LinkUi(Phase.Online, "My-PC", SampleState, SampleState)), HomeActions())
        Page.Clipboard -> ClipboardTab(
            FakeClipboard(), HistoryLock(), FakeCheck(true), lockHistory = false, dots = true,
            turnSyncOn = {}, setup = SetupActions(), now = { CLIP_NOW }, decodeOn = Dispatchers.Unconfined,
        )
        Page.Keys -> KeysScreen(
            KeysUi("My-PC", enabled = true, modifiers = true, screen = false), {}, preview = {},
            actions = KeysActions(screen = { pressed += "Show the PC's screen" }),
            tune = TuneActions({ pressed += "Air mouse settings" }),
            air = AirUi(mouse, true, AirSettings(), { pressed += "Air mouse" }, {}),
        )
        Page.Stats -> StatsScreen(
            StatsUi(PcStats(cpuPercent = 12, memory = Usage(11L shl 30, 32L shl 30)), 0, fresh = true),
            online = true, needsUpdate = false,
        )
        Page.Settings -> SettingsScreen(
            SettingsUi(
                theme = ThemeChoice.Dark, widgetButtons = WidgetButtons.DEFAULT, pcName = "My-PC", phase = Phase.Online,
                pairedAt = 1_798_070_400_000, version = "0.9.0", localNetworkMissing = false, access = Allowed,
            ),
            SettingsActions(),
        )
        Page.Apps -> AppsScreen(AppsUi(SampleApps), "My-PC", Reach.Online, AppsActions(back = { pressed += "Back" }))
        Page.Arrange -> ArrangeScreen(PadLayout(), 613f, done = { pressed += "Done" }, cancel = { pressed += "Cancel" })
    }

    private fun show() {
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, text)) {
                TetherTheme(dark) {
                    Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                        key(page) { WithBottomBar(Tab.Home, {}, bar = page != Page.Arrange) { Shown() } }
                    }
                }
            }
        }
        compose.waitForIdle()
    }

    private fun eachPage(check: (Page) -> Unit) = Page.entries.forEach {
        page = it
        compose.waitForIdle()
        check(it)
    }

    /** Some titles are also in the bar below. */
    private fun title(): SemanticsNodeInteraction =
        compose.onAllNodes(hasText(page.title), useUnmergedTree = true).let { all ->
            val tops = all.fetchSemanticsNodes().map { it.positionInRoot.y }
            all[tops.indexOf(tops.min())]
        }

    private fun SemanticsNodeInteraction.laidOut(): TextLayoutResult {
        val results = mutableListOf<TextLayoutResult>()
        performSemanticsAction(SemanticsActions.GetTextLayoutResult) { val _ = it(results) }
        return results.single()
    }

    private fun shot(name: String) {
        compose.waitForIdle()
        captureScreenRoboImage("${System.getProperty("tether.shots")}/header-$name.png")
    }

    @Test
    fun pictures() {
        show()
        eachPage { shot("${it.name.lowercase()}-dark") }
        page = Page.Keys
        dark = false
        shot("keys-light")
    }

    @Test
    @Config(qualifiers = "w360dp-h780dp-xhdpi")
    fun pictures_on_a_narrow_phone_with_large_text() = largeKeys("360")

    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    fun pictures_on_the_narrowest_phone_with_large_text() = largeKeys("320")

    private fun largeKeys(name: String) {
        page = Page.Keys
        text = 2f
        show()
        shot("keys-$name-large-dark")
    }

    @Test
    fun the_title_does_not_jump_from_page_to_page() {
        show()
        eachPage {
            val at = title().getUnclippedBoundsInRoot()
            assertEquals("$it", 20.sp, title().laidOut().layoutInput.style.fontSize)
            // Home has a second line under it.
            if (it == Page.Home) assertEquals("$it", 10f, at.top.value, 0.6f)
            else {
                assertEquals("$it", 30f, (at.top + at.bottom).value / 2, 0.6f)
                val row = compose.onNodeWithTag("header").getUnclippedBoundsInRoot()
                assertEquals("$it", 10f, row.top.value, 0.6f)
                assertEquals("$it", 40f, (row.bottom - row.top).value, 0.6f)
            }
        }
        page = Page.Keys
        assertEquals(58f, compose.onNodeWithTag("touchpad").getUnclippedBoundsInRoot().top.value, 0.6f)
    }

    /** Where the first thing under the row begins, in dp. Before the header became smaller: 55, 55 and 53. */
    @Test
    fun no_page_begins_lower_than_with_the_old_header() {
        show()
        for ((each, most) in listOf(Page.Clipboard to 55f, Page.Stats to 55f, Page.Settings to 53f, Page.Keys to 66f)) {
            page = each
            compose.waitForIdle()
            val picture = compose.onRoot().captureToImage().toPixelMap()
            val x = with(compose.density) { 60.dp.roundToPx() }
            val from = with(compose.density) { 46.dp.roundToPx() }
            val top = (from until picture.height).first { picture[x, it] != picture[2, 2] }
            val at = with(compose.density) { top.toDp().value }
            assertTrue("$each: $at", at in most - 8.5f..most)
        }
    }

    private val buttons = mapOf(
        Page.Keys to listOf("Air mouse", "Show the PC's screen", "Air mouse settings"),
        Page.Apps to listOf("Back"),
        Page.Arrange to listOf("Cancel", "Done"),
    )

    /** They look smaller than what they take of a finger, and stand 8 dp apart. */
    @Test
    fun the_buttons_are_drawn_40_dp() {
        page = Page.Keys
        show()
        val picture = compose.onRoot().captureToImage().toPixelMap()
        val ground = picture[2, 2]
        for (each in buttons.getValue(Page.Keys)) {
            val at = compose.onNodeWithContentDescription(each).getUnclippedBoundsInRoot()
            val x = (at.left + at.right) / 2
            val y = (at.top + at.bottom) / 2
            // Whether something is drawn this far from the middle, to all four sides.
            fun drawn(far: Float) = listOf(x - far.dp to y, x + far.dp to y, x to y - far.dp, x to y + far.dp).map { (left, top) ->
                with(compose.density) { picture[left.roundToPx(), top.roundToPx()] } != ground
            }
            assertEquals(each, List(4) { true }, drawn(18.5f))
            assertEquals(each, List(4) { false }, drawn(21.5f))
        }
    }

    /** Also pressed right at the edges of the 48 dp: there it is that button, and no other. */
    private fun everythingFits() {
        for (size in listOf(1f, 1.3f, 2f)) {
            text = size
            eachPage {
                val name = "$it, $size"
                title().whole()
                val names = buttons[it] ?: return@eachPage
                val places = names.map { each ->
                    compose.onNode(hasContentDescription(each) or hasText(each)).getUnclippedBoundsInRoot()
                }
                assertTrue("$name: the title is clear", it == Page.Apps || title().getUnclippedBoundsInRoot().right <= places[0].left)
                for ((a, b) in places.zipWithNext()) assertTrue("$name: $a, $b", a.right <= b.left + 0.6.dp)
                for ((each, at) in names.zip(places)) {
                    assertTrue("$name, $each: $at", at.right - at.left >= 47.5.dp && at.bottom - at.top >= 47.5.dp)
                    val x = (at.left + at.right) / 2
                    val y = (at.top + at.bottom) / 2
                    for ((left, top) in listOf(at.left + 1.dp to y, at.right - 1.dp to y, x to at.top + 1.dp, x to at.bottom - 1.dp)) {
                        pressed.clear()
                        compose.onRoot().performTouchInput {
                            down(Offset(left.toPx(), top.toPx()))
                            up()
                        }
                        compose.waitForIdle()
                        assertEquals("$name, at $left, $top", listOf(each), pressed)
                    }
                }
            }
        }
    }

    @Test
    fun every_button_takes_a_finger_and_every_title_is_whole() {
        show()
        everythingFits()
    }

    @Test
    @Config(qualifiers = "w360dp-h780dp-xhdpi")
    fun also_on_a_narrow_phone() {
        show()
        everythingFits()
    }

    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    fun also_on_the_narrowest_phone() {
        show()
        everythingFits()
    }
}
