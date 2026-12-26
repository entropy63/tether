package app.tether.phone

import android.app.Application
import android.content.Context
import android.graphics.drawable.ColorDrawable
import android.provider.Settings.Global
import androidx.activity.ComponentActivity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.core.view.WindowCompat
import app.tether.phone.data.Settings
import app.tether.phone.data.ThemeChoice
import app.tether.phone.find.RingActivity
import app.tether.phone.ui.settings.ThemeTile
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LightColors
import app.tether.phone.ui.theme.TetherColors
import app.tether.phone.ui.theme.TetherTheme
import app.tether.phone.ui.theme.colors
import app.tether.phone.widget.widgetColors
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
class ThemeTest {
    private val context: Application get() = RuntimeEnvironment.getApplication()

    @Test
    fun a_choice_is_kept() {
        assertEquals(ThemeChoice.System, Settings(context).prefs.value.theme)
        ThemeChoice.entries.forEach {
            Settings(context).setTheme(it)
            assertEquals(it, Settings(context).prefs.value.theme)
        }
    }

    @Test
    fun a_choice_this_version_does_not_know_is_the_systems_and_nothing_else_is_lost() {
        context.getSharedPreferences("settings", Context.MODE_PRIVATE).edit()
            .putString("theme", "Sepia").putBoolean("clip_dots", false).commit()
        val prefs = Settings(context).prefs.value
        assertEquals(ThemeChoice.System, prefs.theme)
        assertFalse(prefs.dots)
    }

    @Test
    fun the_four_stand_in_their_order_and_the_system_never_gives_black() {
        assertEquals(listOf("System", "Dark", "Black", "Light"), ThemeChoice.entries.map { it.name })
        fun both(choice: ThemeChoice) = listOf(true, false).map { night -> choice.colors(night) }
        assertEquals(listOf(DarkColors, LightColors), both(ThemeChoice.System))
        assertEquals(listOf(DarkColors, DarkColors), both(ThemeChoice.Dark))
        assertEquals(listOf(BlackColors, BlackColors), both(ThemeChoice.Black))
        assertEquals(listOf(LightColors, LightColors), both(ThemeChoice.Light))
    }

    @Test
    fun black_is_dark_with_seven_other_colours() {
        val back = BlackColors.copy(
            window = DarkColors.window, card = DarkColors.card, raise = DarkColors.raise, line = DarkColors.line,
            selected = DarkColors.selected, warnFill = DarkColors.warnFill, dangerFill = DarkColors.dangerFill,
        )
        assertEquals(DarkColors, back)
        assertEquals(
            listOf(0xFF000000, 0xFF0B0D18, 0xFF151626, 0xFF242542, 0xFF1F1D46, 0xFF2A2208, 0xFF2B141E).map(::Color),
            with(BlackColors) { listOf(window, card, raise, line, selected, warnFill, dangerFill) },
        )
    }

    @Test
    fun text_is_readable_in_black() {
        fun contrast(ink: Color, behind: Color): Float {
            val (dark, light) = listOf(ink.luminance(), behind.luminance()).sorted()
            return (light + 0.05f) / (dark + 0.05f)
        }
        with(BlackColors) {
            for (behind in listOf(window, card, raise, selected)) {
                for (ink in listOf(text, muted)) assertTrue("$ink on $behind", contrast(ink, behind) >= 4.5f)
            }
            for ((ink, behind) in listOf(
                onSelected to selected, danger to raise, danger to dangerFill, warn to warnFill, accent to card,
            )) assertTrue("$ink on $behind", contrast(ink, behind) >= 4.5f)
        }
    }

    @Test
    fun widgets_wear_dark_where_the_app_wears_black() {
        assertEquals(DarkColors to DarkColors, widgetColors(ThemeChoice.Black))
        assertEquals(DarkColors to DarkColors, widgetColors(ThemeChoice.Dark))
        assertEquals(LightColors to DarkColors, widgetColors(ThemeChoice.System))
        assertEquals(LightColors to LightColors, widgetColors(ThemeChoice.Light))
    }
}

/** What Android draws around the page, on a phone that is set to light itself. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-notnight-xhdpi")
class ThemeWindowTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()

    private fun assertDressed(activity: ComponentActivity, colors: TetherColors) {
        val bars = WindowCompat.getInsetsController(activity.window, activity.window.decorView)
        assertEquals(!colors.dark, bars.isAppearanceLightStatusBars)
        assertEquals(!colors.dark, bars.isAppearanceLightNavigationBars)
        assertEquals(colors.window.toArgb(), (activity.window.decorView.background as ColorDrawable).color)
    }

    @Test
    fun the_bars_and_the_window_follow_the_choice_at_once() {
        val app = RuntimeEnvironment.getApplication() as TetherApp
        fun choose(choice: ThemeChoice, colors: TetherColors) {
            // Not through the app: that also asks Android for the night, which would do some of it.
            compose.runOnUiThread { app.settings.setTheme(choice) }
            compose.waitForIdle()
            assertDressed(compose.activity, colors)
        }
        choose(ThemeChoice.System, LightColors)
        choose(ThemeChoice.Black, BlackColors)
        choose(ThemeChoice.Dark, DarkColors)
        choose(ThemeChoice.Light, LightColors)
    }

    @Test
    fun the_ring_screen_too() {
        val app = RuntimeEnvironment.getApplication() as TetherApp
        // Without a test clock the pulsing rings would draw frames for ever.
        Global.putFloat(app.contentResolver, Global.ANIMATOR_DURATION_SCALE, 0f)
        app.settings.setTheme(ThemeChoice.Black)
        app.ringer.ring(1001)
        try {
            val ring = Robolectric.buildActivity(RingActivity::class.java).setup().get()
            shadowOf(ring.mainLooper).idle()
            compose.waitForIdle()
            assertDressed(ring, BlackColors)
        } finally {
            app.ringer.stop()
        }
    }
}

/** Where the theme is chosen: four fit, also on a narrow phone and with large text. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ThemeTileTest {
    @get:Rule val compose = createComposeRule()

    private val chosen = mutableListOf<ThemeChoice>()

    /** Shows the tile and gives how many rows it took. No name may be broken. */
    private fun rows(text: Float): Int {
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, text)) {
                TetherTheme(BlackColors) { ThemeTile(ThemeChoice.Black) { chosen += it } }
            }
        }
        val tops = ThemeChoice.entries.map { choice ->
            val node = compose.onNodeWithText(choice.name).fetchSemanticsNode()
            val laid = mutableListOf<TextLayoutResult>()
            node.config[SemanticsActions.GetTextLayoutResult].action!!(laid)
            assertEquals(choice.name, 1, laid.single().lineCount)
            node.boundsInRoot.top
        }
        return tops.distinct().size
    }

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    fun one_row_on_a_usual_phone() {
        assertEquals(1, rows(1f))
        compose.onNodeWithText("Light").performClick()
        assertEquals(listOf(ThemeChoice.Light), chosen)
    }

    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    fun one_row_on_a_narrow_phone() = assertEquals(1, rows(1f))

    @Test
    @Config(qualifiers = "w320dp-h711dp-xhdpi")
    fun two_and_two_on_a_narrow_phone_with_large_text() = assertEquals(2, rows(2f))

    @Test
    @Config(qualifiers = "w412dp-h915dp-xhdpi")
    fun two_and_two_with_large_text() = assertEquals(2, rows(2f))
}
