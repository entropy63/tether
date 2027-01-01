package app.tether.phone

import android.graphics.BitmapFactory
import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import app.tether.phone.link.InviteStop
import app.tether.phone.link.InviteUi
import app.tether.phone.ui.settings.AddDevice
import app.tether.phone.ui.settings.AddDeviceTile
import app.tether.phone.ui.setup.InviteScreen
import app.tether.phone.ui.setup.decodeQr
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LightColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** "Add a phone or tablet" in every theme, on a phone and a tablet. The code is made up. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w384dp-h824dp-xhdpi")
class InviteScreenshotTest(private val theme: String) {
    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun themes() = listOf("dark", "black", "light")
    }

    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private var scene by mutableStateOf<@Composable () -> Unit>({})
    private var text by mutableStateOf(1f)

    private fun file(name: String) = "${System.getProperty("tether.shots")}/invite-$name-$theme.png"

    private fun shots(name: String, large: Boolean, pages: List<Pair<String, @Composable () -> Unit>>) {
        compose.setContent {
            TetherTheme(if (theme == "black") BlackColors else if (theme == "dark") DarkColors else LightColors) {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, text)) {
                    Box(Modifier.fillMaxSize().background(LocalColors.current.window)) { scene() }
                }
            }
        }
        for ((page, content) in pages) {
            for (size in if (large) listOf(1f, 2f) else listOf(1f)) {
                text = size
                scene = content
                compose.waitForIdle()
                // A question's buttons come on a moment later.
                compose.mainClock.advanceTimeBy(1_000)
                compose.waitForIdle()
                val file = file("$name-$page${if (size > 1) "-large" else ""}")
                captureScreenRoboImage(file)
                if (page == "code") {
                    // And the scanner reads it off this very picture, beside all the words.
                    val picture = BitmapFactory.decodeFile(file)
                    val read = decodeQr(luminance(picture), picture.width, picture.width, picture.height)
                    assertEquals(file, SampleCode, read)
                }
            }
        }
    }

    @Composable
    private fun Page(ui: InviteUi) = InviteScreen(ui, { 0 }, { _, _ -> }, {}, {})

    private val pages = listOf<Pair<String, @Composable () -> Unit>>(
        "code" to { Page(InviteUi.Code(SampleCode, 107_000)) },
        "asks" to { Page(InviteUi.Question(1, "Tablet", null, 52_000)) },
        "asks-taken" to { Page(InviteUi.Question(2, "Phone", "Phone 2", 52_000)) },
        "added" to { Page(InviteUi.Added("Tablet")) },
        "over" to { Page(InviteUi.Over(InviteStop.Expired)) },
        "tile" to {
            Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                AddDevice.entries.forEach { AddDeviceTile(it) {} }
            }
        },
    )

    @Test
    fun phone() = shots("phone", large = true, pages)

    @Test
    fun phone_asking() {
        // The circle turns for ever.
        compose.mainClock.autoAdvance = false
        shots("phone", large = false, listOf("asking" to { Page(InviteUi.Asking) }))
    }

    @Test
    @Config(qualifiers = "w800dp-h360dp-land-xhdpi")
    fun phone_on_its_side() = shots("side", large = false, pages.take(3))

    @Test
    @Config(qualifiers = "w800dp-h1280dp-xhdpi")
    fun tablet() = shots("tablet", large = true, pages.take(3))

    @Test
    @Config(qualifiers = "w1280dp-h800dp-land-xhdpi")
    fun tablet_on_its_side() = shots("tablet-side", large = false, pages.take(3))
}
