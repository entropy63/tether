package app.tether.phone

import android.view.ViewGroup
import android.widget.LinearLayout
import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.LayoutDirection
import app.tether.phone.clip.Notices
import app.tether.phone.clip.SaveIn
import app.tether.phone.data.ThemeChoice
import app.tether.phone.link.Phase
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.settings.SaveFolderUi
import app.tether.phone.ui.settings.SettingsActions
import app.tether.phone.ui.settings.SettingsScreen
import app.tether.phone.ui.settings.SettingsUi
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
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.util.Locale

private const val PHONE = "w412dp-h915dp-xhdpi"
private const val TABLET = "w1318dp-h824dp-xhdpi"
private const val TITLE = "Save files from your PC in"

/** Pictures of the folder for files from the PC: its row, its sheet and the notices. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class SaveFolderShotsTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private var rtl by mutableStateOf(false)
    private var colors: TetherColors by mutableStateOf(DarkColors)
    private var folder by mutableStateOf(SaveFolderUi())
    private var round by mutableIntStateOf(0)
    private val own = SaveIn.Folder("content://test/tree/a", "Music/From my PC")
    private val card = SaveIn.Folder("content://test/tree/b", "SD card/Films")

    private fun start() {
        Locale.setDefault(Locale.UK)
        compose.setContent {
            CompositionLocalProvider(LocalLayoutDirection provides if (rtl) LayoutDirection.Rtl else LayoutDirection.Ltr) {
                TetherTheme(colors) {
                    Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                        key(round) {
                            WithBottomBar(Tab.Settings, {}) {
                                SettingsScreen(
                                    SettingsUi(
                                        ThemeChoice.Dark, emptyList(), "My-PC", Phase.Online, null, "0.0.0",
                                        localNetworkMissing = false, access = Allowed, tellDownloads = true, saveFolder = folder,
                                    ),
                                    SettingsActions(),
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    private fun take(name: String, ui: SaveFolderUi, sheet: Boolean = false, themes: String = "dark light") {
        folder = ui
        for (theme in themes.split(' ')) {
            colors = if (theme == "dark") DarkColors else LightColors
            round++
            compose.waitForIdle()
            // The one below it, so that the tile is whole.
            compose.onNodeWithText("Tell me when a download finishes").performScrollTo()
            if (sheet) compose.onNodeWithText(TITLE).performClick()
            compose.waitForIdle()
            captureScreenRoboImage("${System.getProperty("tether.shots")}/$name-$theme.png")
        }
    }

    private fun everything(device: String) {
        start()
        take("$device-tile", SaveFolderUi())
        take("$device-tile-own-folder", SaveFolderUi(own), themes = "dark")
        take("$device-sheet", SaveFolderUi(own), sheet = true)
        take("$device-not-reachable", SaveFolderUi(card, reachable = false))
        rtl = true
        take("$device-right-to-left", SaveFolderUi(card, reachable = false), themes = "dark")
        take("$device-right-to-left-sheet", SaveFolderUi(card), sheet = true, themes = "dark")
    }

    /** The phone's own setting: the sheet has a window of its own, which asks that. */
    private fun large(device: String) {
        start()
        take("$device-large-text", SaveFolderUi(card, reachable = false), themes = "dark")
        take("$device-large-text-sheet", SaveFolderUi(own), sheet = true, themes = "dark")
    }

    @Test
    @Config(qualifiers = PHONE, fontScale = 2f)
    fun large_text_on_a_phone() = large("phone")

    @Test
    @Config(qualifiers = TABLET, fontScale = 2f)
    fun large_text_on_a_tablet() = large("tablet")

    @Test
    @Config(qualifiers = PHONE)
    fun on_a_phone() = everything("phone")

    @Test
    @Config(qualifiers = TABLET)
    fun on_a_tablet() = everything("tablet")

    private fun notices(device: String, wide: Int) {
        val app = RuntimeEnvironment.getApplication()
        val manager = app.getSystemService(android.app.NotificationManager::class.java)
        val notices = Notices(app)
        val shown = listOf(
            "Download/Tether" to null, "Music/From my PC" to null, "Download/Tether" to "SD card/Films", null to null,
        ).map { (folder, refused) ->
            manager.cancelAll()
            notices.received("item", folder, refused)
            shadowOf(manager).allNotifications.single()
        }
        for (night in listOf(true, false)) {
            RuntimeEnvironment.setQualifiers(if (night) "+night" else "+notnight")
            compose.runOnUiThread {
                compose.activity.setContentView(
                    LinearLayout(compose.activity).apply {
                        orientation = LinearLayout.VERTICAL
                        setBackgroundColor(if (night) 0xFF1B1D24.toInt() else 0xFFF2F2F5.toInt())
                        for (one in shown) {
                            addView(noticeView(app, one, open = true, night = night, text = 1f, wide = wide), ViewGroup.LayoutParams(-1, -2))
                        }
                    },
                )
            }
            compose.waitForIdle()
            captureScreenRoboImage("${System.getProperty("tether.shots")}/$device-notices-${if (night) "dark" else "light"}.png")
        }
    }

    @Test
    @Config(qualifiers = PHONE)
    fun the_notices() = notices("phone", 388)

    @Test
    @Config(qualifiers = TABLET)
    fun the_notices_on_a_tablet() = notices("tablet", 600)
}
