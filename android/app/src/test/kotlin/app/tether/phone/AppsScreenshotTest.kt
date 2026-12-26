package app.tether.phone

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import app.tether.phone.apps.AppIcon
import app.tether.phone.apps.AppsUi
import app.tether.phone.apps.Said
import app.tether.phone.apps.Saying
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.apps.AppsActions
import app.tether.phone.ui.apps.AppsScreen
import app.tether.phone.ui.apps.Reach
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LightColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** "Open an app" as the owner approved it, with made-up apps, in the three themes. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class AppsScreenshotTest(private val theme: String) {
    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun themes() = listOf("dark", "light", "black")
    }

    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private fun show(text: Float = 1f, content: @Composable () -> Unit) {
        RuntimeEnvironment.setFontScale(text)
        val colors = when (theme) {
            "dark" -> DarkColors
            "light" -> LightColors
            else -> BlackColors
        }
        compose.setContent {
            TetherTheme(colors) { Box(Modifier.fillMaxSize().background(LocalColors.current.window)) { content() } }
        }
        compose.waitForIdle()
    }

    private fun shot(name: String) {
        compose.waitForIdle()
        captureScreenRoboImage("${System.getProperty("tether.shots")}/apps-$name-$theme.png")
    }

    /** The colours and signs of the approved drawing, as a PC would send them: 96 x 96. */
    private val drawn = mapOf(
        "Browser" to ("#2F6FED" to R.drawable.ic_wifi), "Music" to ("#1F9D57" to R.drawable.ic_speaker),
        "Files" to ("#D08A12" to R.drawable.ic_folder), "Notes" to ("#C2456B" to R.drawable.ic_text),
        "Photos" to ("#8A4FD6" to R.drawable.ic_image), "Videos" to ("#C4472F" to R.drawable.ic_video),
        "Calculator" to ("#4B5876" to R.drawable.ic_keyboard), "Camera" to ("#1F8A9A" to R.drawable.ic_camera),
        "Calendar" to ("#3B63C9" to R.drawable.ic_clock), "Games" to ("#5B46D6" to R.drawable.ic_next),
        "Mail" to ("#2C7BC0" to R.drawable.ic_clipboard), "Paint" to ("#B4549B" to R.drawable.ic_tune),
        "PC settings" to ("#56607E" to R.drawable.ic_settings), "Terminal" to ("#28314F" to R.drawable.ic_chart),
        "Voice recorder" to ("#A8432F" to R.drawable.ic_headphones), "Weather" to ("#2E86C1" to R.drawable.ic_bulb),
        "Remote desktop" to ("#3F6B8F" to R.drawable.ic_monitor),
        "Screen recorder and editor" to ("#7B4B2A" to R.drawable.ic_fullscreen),
    )

    private fun icon(name: String): AppIcon {
        val (color, sign) = drawn.getValue(name)
        val bitmap = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).also { it.color = Color.parseColor(color) }
        canvas.drawRoundRect(0f, 0f, 96f, 96f, 25f, 25f, paint)
        compose.activity.getDrawable(sign)!!.run {
            setTint(Color.WHITE)
            setBounds(23, 23, 73, 73)
            draw(canvas)
        }
        return AppIcon(1, bitmap.asImageBitmap())
    }

    private val pins = listOf("Browser", "Music", "Files", "Games", "Notes", "Photos").map { sample(it).id }
    private val full by lazy {
        AppsUi(SampleApps, pins, SampleApps.associate { it.id to icon(it.name) }, looked = true)
    }

    @Composable
    private fun Page(ui: AppsUi, reach: Reach = Reach.Online, bar: Boolean = true) {
        WithBottomBar(Tab.Home, {}, bar = bar) { AppsScreen(ui, "My-PC", reach, AppsActions()) }
    }

    @Composable
    private fun Home(phase: Phase, state: PcState = SampleState.copy(apps = true)) {
        WithBottomBar(Tab.Home, {}) {
            HomeScreen(homeUi(LinkUi(phase, "My-PC", state.takeIf { phase == Phase.Online }, state)), HomeActions())
        }
    }

    private fun home(name: String, phase: Phase, text: Float = 1f) {
        show(text) { Home(phase) }
        compose.onNode(hasScrollAction()).performSemanticsAction(SemanticsActions.ScrollBy) { val _ = it(0f, 5_000f) }
        shot(name)
    }

    @Test
    fun home_end() = home("home", Phase.Online)

    @Test
    fun home_end_out_of_reach() = home("home-off", Phase.Off)

    @Test
    fun home_end_with_large_text() = home("home-large", Phase.Online, 2f)

    @Test
    fun page_with_pins() {
        show { Page(full) }
        shot("pins")
    }

    @Test
    fun page_without_pins() {
        show { Page(full.copy(pins = emptyList())) }
        shot("no-pins")
    }

    @Test
    fun opening() {
        show { Page(full.copy(said = Saying(Said.Opening("Music")))) }
        shot("opening")
    }

    @Test
    fun locked() {
        show { Page(full.copy(said = Saying(Said.Locked))) }
        shot("locked")
    }

    @Test
    fun locked_with_large_text() {
        show(2f) { Page(full.copy(said = Saying(Said.Locked))) }
        shot("locked-large")
    }

    private fun search(name: String, words: String, text: Float = 1f) {
        show(text) { Page(full, bar = false) }
        compose.onNodeWithTag("search").performTextInput(words)
        shot(name)
    }

    // About the room that is left above the phone's keyboard.
    @Test
    @Config(qualifiers = "w412dp-h600dp-xhdpi")
    fun searching() = search("search", "re")

    @Test
    @Config(qualifiers = "w412dp-h600dp-xhdpi")
    fun nothing_found() = search("search-none", "zebra")

    @Test
    @Config(qualifiers = "w360dp-h440dp-xhdpi")
    fun searching_with_large_text() = search("search-large", "re", 2f)

    @Test
    @Config(qualifiers = "w824dp-h150dp-land-xhdpi")
    fun searching_lying_down() = search("search-land", "re")

    private fun sheet(name: String, app: String, text: Float = 1f) {
        show(text) { Page(full) }
        compose.onAllNodesWithContentDescription("$app, opens on My-PC").onFirst().performTouchInput { longClick() }
        shot(name)
    }

    @Test
    fun held() = sheet("sheet", "Calendar")

    @Test
    fun held_and_pinned() = sheet("sheet-pinned", "Photos")

    @Test
    fun held_with_large_text() = sheet("sheet-large", "Calculator", 2f)

    @Test
    fun first_load() {
        show { Page(AppsUi(looked = true)) }
        shot("first-load")
    }

    @Test
    fun icons_on_their_way() {
        show { Page(full.copy(icons = full.icons.filterKeys { it in pins.take(3) })) }
        shot("letters")
    }

    @Test
    fun not_reached() {
        show { Page(full, Reach.Away) }
        shot("away")
    }

    @Test
    fun not_reached_and_nothing_kept() {
        show { Page(AppsUi(looked = true), Reach.Away) }
        shot("away-empty")
    }

    @Test
    fun large_text() {
        show(2f) { Page(full) }
        shot("large")
    }

    @Test
    @Config(qualifiers = "w360dp-h740dp-xhdpi")
    fun narrow_phone() {
        show { Page(full) }
        shot("360")
    }

    @Test
    @Config(qualifiers = "w360dp-h740dp-xhdpi")
    fun narrow_phone_with_large_text() {
        show(2f) { Page(full) }
        shot("360-large")
    }

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun lying_down() {
        show { Page(full) }
        shot("land")
    }

    @Test
    @Config(qualifiers = "w740dp-h360dp-land-xhdpi")
    fun lying_down_with_large_text() {
        show(2f) { Page(full) }
        shot("land-large")
    }
}
