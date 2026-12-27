package app.tether.phone

import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.DpRect
import androidx.compose.ui.unit.dp
import app.tether.phone.input.AirClick
import app.tether.phone.input.AirMouse
import app.tether.phone.input.AirMove
import app.tether.phone.input.AirSettings
import app.tether.phone.input.PadSettings
import app.tether.phone.screen.PcScreen
import app.tether.phone.screen.Quality
import app.tether.phone.screen.ScreenInfo
import app.tether.phone.screen.ScreenPhase
import app.tether.phone.screen.ScreenUi
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.keys.AirUi
import app.tether.phone.ui.keys.KeysScreen
import app.tether.phone.ui.keys.KeysUi
import app.tether.phone.ui.keys.PadLayout
import app.tether.phone.ui.keys.Round
import app.tether.phone.ui.keys.Strip
import app.tether.phone.ui.keys.TuneActions
import app.tether.phone.ui.keys.inRound
import app.tether.phone.ui.screen.PaneUi
import app.tether.phone.ui.screen.ScreenPane
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LightColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The pictures of the drawing, and the same on other phones; what is on them is whole and in its place. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class AirScreenshotTest(private val theme: String) {
    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun themes() = listOf("dark", "light", "black")
    }

    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private var settings by mutableStateOf(AirSettings())
    private var on by mutableStateOf(true)
    private var tuning by mutableStateOf(false)
    private var ui by mutableStateOf(KeysUi("My-PC", enabled = true, modifiers = true, screen = false))
    private var pad by mutableStateOf(PadSettings())
    private val mouse = AirMouse(FakeMotion()) { 0 }

    private val picture: @Composable (Boolean) -> Unit = { inline ->
        val screens = listOf(PcScreen(0, "Main screen", true))
        val info = ScreenInfo(screens, 0, 1280, 720)
        if (inline) ScreenPane(PaneUi(ScreenUi(ScreenPhase.Showing, info, 0.5f to 0.5f), Quality.WIFI), { _, _ -> }, {}, {})
    }

    private fun show(text: Float = 1f, bar: Boolean = true) {
        val colors = when (theme) {
            "dark" -> DarkColors
            "light" -> LightColors
            else -> BlackColors
        }
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, text)) {
                TetherTheme(colors) {
                    Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                        WithBottomBar(Tab.Keys, {}, bar = bar) {
                            KeysScreen(
                                ui, {}, preview = picture, settings = pad, tuning = tuning,
                                tune = TuneActions({ tuning = !tuning }),
                                air = AirUi(mouse.also { it.settings = settings; it.on = on }, on, settings, { on = it }, { settings = it }),
                            )
                        }
                    }
                }
            }
        }
        compose.waitForIdle()
    }

    private fun shot(name: String) {
        compose.waitForIdle()
        if (on) everythingIsInPlace(name)
        captureScreenRoboImage("${System.getProperty("tether.shots")}/air-$name-$theme.png")
    }

    private fun start() = compose.runOnUiThread { mouse.start() }

    private fun bounds(tag: String) = compose.onNodeWithTag(tag).getUnclippedBoundsInRoot()
    private infix fun DpRect.within(other: DpRect) =
        left >= other.left - 0.5.dp && top >= other.top - 0.5.dp && right <= other.right + 0.5.dp && bottom <= other.bottom + 0.5.dp

    /** No word is cut, the circle is on its area and clear of the strip, and the header is whole. */
    private fun everythingIsInPlace(name: String) {
        val circle = bounds("air circle")
        assertTrue("$name: $circle on ${bounds("touchpad")}", circle within bounds("touchpad"))
        assertTrue(name, circle.right - circle.left >= 47.5.dp)
        if (pad.layout.strip == Strip.Right) assertTrue(name, circle.right <= bounds("scroll").left)
        val words = compose.onAllNodes(
            SemanticsMatcher.keyIsDefined(SemanticsActions.GetTextLayoutResult).and(hasAnyAncestor(hasTestTag("air circle"))),
            useUnmergedTree = true,
        )
        repeat(words.fetchSemanticsNodes().size) { words[it].whole() }
        val title = compose.onNodeWithTag("title")
        title.whole()
        val button = compose.onNodeWithContentDescription("Air mouse").getUnclippedBoundsInRoot()
        assertTrue("$name: $button", title.getUnclippedBoundsInRoot().right < button.left)
        assertEquals(name, 48f, (button.right - button.left).value, 0.6f)
        assertEquals(name, 48f, (button.bottom - button.top).value, 0.6f)
    }

    @Test
    fun the_five_of_the_drawing() {
        on = false
        show()
        shot("off")
        on = true
        shot("hold-ready")
        start()
        shot("hold")
        settings = AirSettings(AirMove.Toggle)
        shot("toggle-ready")
        start()
        shot("toggle")
        compose.runOnUiThread { mouse.stop() }
        tuning = true
        settings = AirSettings()
        shot("settings")
        settings = AirSettings(AirMove.Toggle)
        shot("settings-toggle")
        settings = AirSettings(AirMove.Toggle, AirClick.Volume)
        shot("settings-volume")
    }

    /** As the drawing has it: a higher touch area than the app starts with. */
    @Test
    fun on_an_area_as_high_as_drawn() {
        pad = PadSettings(PadLayout(padHeight = 392))
        show()
        start()
        shot("high")
    }

    private fun all(name: String, text: Float = 1f, bar: Boolean = true) {
        show(text, bar)
        shot(name)
        start()
        shot("$name-moving")
        compose.runOnUiThread { mouse.stop() }
        settings = AirSettings(AirMove.Toggle)
        tuning = true
        compose.waitForIdle()
        shot("$name-settings")
        // Under both headings as much room as drawn.
        fun under(heading: String, choice: String) =
            (compose.onNodeWithText(choice).getUnclippedBoundsInRoot().top -
                compose.onNodeWithText(heading).getUnclippedBoundsInRoot().bottom).value
        assertEquals(name, 10f, under("Move the pointer", "Hold"), 1f)
        assertEquals(name, 10f, under("Click with", "Screen"), 1f)
        // Everything in the panel can be reached, and nothing in it is cut.
        for (label in listOf("Hold", "Toggle", "Screen", "Volume buttons")) {
            val box = compose.onNodeWithText(label).performScrollTo().assertIsDisplayed().getUnclippedBoundsInRoot()
            assertTrue("$name: $label $box", box.bottom - box.top >= 48.dp && box.right - box.left >= 48.dp)
        }
        compose.onNodeWithTag("air speed").performScrollTo().assertIsDisplayed()
        val words = compose.onAllNodes(
            SemanticsMatcher.keyIsDefined(SemanticsActions.GetTextLayoutResult).and(hasAnyAncestor(hasTestTag("air panel"))),
            useUnmergedTree = true,
        )
        val count = words.fetchSemanticsNodes().size
        assertEquals(name, 12, count)
        repeat(count) { words[it].whole() }
        shot("$name-settings-end")
    }

    @Test
    fun with_very_large_text() = all("large", text = 2f)

    @Test
    @Config(qualifiers = "w360dp-h780dp-xhdpi")
    fun on_a_narrow_phone() = all("360")

    @Test
    @Config(qualifiers = "w360dp-h780dp-xhdpi")
    fun on_a_narrow_phone_with_very_large_text() = all("360-large", text = 2f)

    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    fun on_the_narrowest_phone_with_very_large_text() = all("320-large", text = 2f)

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun lying_down() = all("land")

    @Test
    @Config(qualifiers = "w640dp-h360dp-land-xhdpi")
    fun lying_down_small_with_very_large_text() = all("land-large", text = 2f)

    @Test
    fun on_the_least_touch_area() {
        pad = PadSettings(PadLayout(padHeight = PadLayout.LEAST_HEIGHT))
        all("least")
    }

    @Test
    fun with_the_strip_on_the_left() {
        pad = PadSettings(PadLayout(strip = Strip.Left))
        show()
        start()
        shot("strip-left")
        pad = PadSettings(PadLayout(strip = Strip.Off))
        shot("strip-off")
    }

    private fun previewing(name: String) {
        ui = ui.copy(screen = true)
        show()
        shot(name)
        start()
        shot("$name-moving")
    }

    @Test
    fun with_the_preview_above() = previewing("preview")

    @Test
    @Config(qualifiers = "w360dp-h735dp-xhdpi")
    fun with_the_preview_above_on_a_narrow_phone() = previewing("preview-360")

    @Test
    @Config(qualifiers = "w360dp-h660dp-xhdpi")
    fun with_the_preview_above_on_the_lowest_area() = previewing("preview-low")

    @Test
    fun without_the_pc() {
        ui = ui.copy(enabled = false, screen = null)
        show()
        shot("away")
    }
}

class AirRoundTest {
    @Test
    fun the_circle_is_as_drawn_and_gets_smaller_with_its_area() {
        // The two heights of the drawing.
        assertEquals(Round(177f, 218f, 176f, 14f), Round.on(384f, 392f, Strip.Right).let { it.copy(y = Math.round(it.y).toFloat()) })
        assertEquals(Round(177f, 135f, 150f, 14f), Round.on(384f, 270f, Strip.Right))
        for (wide in listOf(150f, 292f, 332f, 384f, 500f)) for (high in 56..600 step 7) for (strip in Strip.entries) {
            val round = Round.on(wide, high.toFloat(), strip)
            val name = "$wide by $high, $strip: $round"
            val out = round.wide / 2 + round.halo
            assertTrue(name, round.wide in 48f..176f)
            assertTrue(name, round.y - out >= 0 && round.y + out <= high)
            val (from, to) = when (strip) {
                Strip.Left -> 48f to wide
                Strip.Right -> 0f to wide - 48
                Strip.Off -> 0f to wide
            }
            assertTrue(name, round.x - out >= from && round.x + out <= to)
            assertTrue(name, round.holds(round.x, round.y) && !round.holds(round.x + round.wide / 2 + 1, round.y))
        }
    }

    @Test
    fun words_have_to_fit_in_the_round() {
        assertTrue(inRound(listOf(80f to 60f), 100f))
        assertFalse(inRound(listOf(82f to 60f), 100f))
        assertFalse(inRound(listOf(10f to 40f, 60f to 50f), 100f))
    }
}
