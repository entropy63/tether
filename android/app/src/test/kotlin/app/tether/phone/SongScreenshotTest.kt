package app.tether.phone

import android.graphics.Bitmap
import android.graphics.Color
import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.tether.phone.link.Mic
import app.tether.phone.link.PcState
import app.tether.phone.link.Song
import app.tether.phone.link.SongUi
import app.tether.phone.link.coverOf
import app.tether.phone.ui.Tile
import app.tether.phone.ui.TileTitle
import app.tether.phone.ui.home.HomeUi
import app.tether.phone.ui.home.SongSmall
import app.tether.phone.ui.home.SongWide
import app.tether.phone.ui.settings.SettingsActions
import app.tether.phone.ui.settings.SettingsScreen
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LightColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import kotlin.random.Random
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The two music boxes alone, with made-up songs, in the three themes. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class SongScreenshotTest(private val theme: String) {
    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun themes() = listOf("dark", "light", "black")

        private const val SIDE = 320
    }

    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private fun cover(name: String) = coverOf(javaClass.classLoader!!.getResourceAsStream("song/$name.jpg")!!.readBytes())!!

    private val white: ImageBitmap =
        Bitmap.createBitmap(SIDE, SIDE, Bitmap.Config.ARGB_8888).also { it.eraseColor(Color.WHITE) }.asImageBitmap()

    /** Every dot black or white. */
    private val noise: ImageBitmap = Random(4).let { dots ->
        val pixels = IntArray(SIDE * SIDE) { if (dots.nextBoolean()) Color.WHITE else Color.BLACK }
        Bitmap.createBitmap(pixels, SIDE, SIDE, Bitmap.Config.ARGB_8888).asImageBitmap()
    }

    private fun shot(name: String, text: Float = 1f, edge: Dp = 14.dp, content: @Composable () -> Unit) {
        RuntimeEnvironment.setFontScale(text)
        val colors = when (theme) {
            "dark" -> DarkColors
            "light" -> LightColors
            else -> BlackColors
        }
        compose.setContent {
            TetherTheme(colors) {
                Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                    Column(Modifier.padding(edge), verticalArrangement = Arrangement.spacedBy(10.dp)) { content() }
                }
            }
        }
        compose.waitForIdle()
        if (name.startsWith("settings")) compose.onNodeWithText("Show the song on your PC", substring = true).performScrollTo()
        captureScreenRoboImage("${System.getProperty("tether.shots")}/song-$name-$theme.png")
    }

    @Composable
    private fun Wide(ui: SongUi, home: HomeUi = soundOf(), modifier: Modifier = Modifier.fillMaxWidth()) =
        SongWide(ui, home, {}, {}, { 0 }, modifier)

    /** Beside something as high as the outputs are. */
    @Composable
    private fun Small(ui: SongUi, home: HomeUi = soundOf()) =
        Row(Modifier.height(IntrinsicSize.Max), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            SongSmall(ui, home, {}, {}, Modifier.weight(1f).fillMaxHeight())
            Tile(Modifier.weight(1f).fillMaxHeight()) { TileTitle("Output") }
        }

    private val long = Song(
        "A very long title that goes on and on, far beyond the end of any screen (Live from the harbour, 2019)",
        "Orla and the Lanterns with the whole Harbour Orchestra and friends", "A browser with a long name of its own",
        playing = true, positionMs = 3_723_000, lengthMs = 7_384_000, next = true,
    )
    private val arabic = Song(
        "عبّارة المساء إلى الميناء القديم", "القوارب الورقية", "Music",
        playing = false, positionMs = 12_000, lengthMs = 200_000, next = true, previous = true,
    )
    private val muted = soundOf(PcState(volume = 42, muted = true, mixer = true, mic = Mic(60, true), song = true))

    @Test
    fun as_drawn() = shot("drawn") {
        Wide(SongUi(Ferry, 0, cover("ferry")))
        Small(SongUi(Ferry, 0, cover("ferry")))
        Small(SongUi(Hills.copy(playing = true), 0, cover("hills")), muted)
    }

    @Test
    fun without_a_picture() = shot("no-picture") {
        Wide(SongUi(Ferry.copy(picture = null), 0))
        Small(SongUi(Ferry.copy(picture = null), 0))
        Wide(SongUi(Song("Night Radio", app = "Browser", playing = true), 0), muted)
    }

    @Test
    fun on_any_picture() = shot("white-noise") {
        Wide(SongUi(Ferry, 0, white))
        Wide(SongUi(Ferry, 0, noise), muted)
        Small(SongUi(Ferry, 0, noise))
    }

    @Test
    fun long_and_arabic() = shot("long-arabic") {
        Wide(SongUi(long, 0, cover("hills")))
        Wide(SongUi(arabic, 0, cover("hills")))
        Small(SongUi(long, 0, cover("ferry")))
    }

    @Test
    fun large_text() = shot("large", text = 2f) {
        Wide(SongUi(Ferry, 0, cover("ferry")))
        Small(SongUi(Hills, 0, cover("hills")))
    }

    private fun settings(name: String, wanted: Boolean, allowed: Boolean, text: Float = 1f) = shot(name, text, 0.dp) {
        SettingsScreen(songSettings(wanted, allowed), SettingsActions())
    }

    @Test
    fun the_row_in_settings() = settings("settings", wanted = false, allowed = false)

    @Test
    fun not_allowed_by_android() = settings("settings-not-allowed", wanted = true, allowed = false)

    @Test
    fun not_allowed_in_large_text() = settings("settings-large", wanted = true, allowed = false, text = 2f)

    @Test
    fun allowed_by_android() = settings("settings-on", wanted = true, allowed = true)

    @Test
    @Config(qualifiers = "w1280dp-h800dp-land-hdpi")
    fun a_tablet() = shot("tablet") {
        Row(Modifier.padding(start = 640.dp).height(IntrinsicSize.Max), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Wide(SongUi(Ferry, 0, cover("ferry")), modifier = Modifier.weight(1.7f).fillMaxHeight())
            Tile(Modifier.weight(1f).fillMaxHeight()) { TileTitle("Output") }
        }
        Row(Modifier.padding(start = 640.dp).height(320.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Wide(SongUi(arabic.copy(picture = null), 0), modifier = Modifier.weight(1.7f).fillMaxHeight())
            Tile(Modifier.weight(1f).fillMaxHeight()) { TileTitle("Output") }
        }
    }
}
