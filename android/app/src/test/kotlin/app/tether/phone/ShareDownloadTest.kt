package app.tether.phone

import android.content.Intent
import android.net.Uri
import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.LayoutDirection
import app.tether.phone.data.Settings
import app.tether.phone.ui.settings.SettingsActions
import app.tether.phone.ui.settings.SettingsScreen
import app.tether.phone.clip.ForDownload
import app.tether.phone.link.Answer
import app.tether.phone.link.DownloadAnswer
import app.tether.phone.link.DownloadLook
import app.tether.phone.link.LinkCode
import app.tether.phone.ui.downloads.AddDownloadSheet
import app.tether.phone.ui.downloads.ShareSheet
import app.tether.phone.ui.downloads.whyText
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LightColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherColors
import app.tether.phone.ui.theme.TetherTheme
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import java.io.ByteArrayInputStream
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** A link or a torrent that is shared to Tether, or opened with it. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class ShareDownloadTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val other = Uri.parse("content://org.example.files/7")
    private fun of(intent: Intent, name: String? = null) =
        ForDownload.of(intent, mayRead = { it.scheme == "content" && it.authority == "org.example.files" }, nameOf = { name })
    private fun text(text: String) = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
    private fun file(uri: Uri, type: String) = Intent(Intent.ACTION_SEND).setType(type).putExtra(Intent.EXTRA_STREAM, uri)

    @Test
    fun one_link_or_one_torrent_can_be_downloaded_and_nothing_else() {
        assertEquals("https://example.org/a.iso", (of(text(" https://example.org/a.iso ")) as ForDownload.Link).link)
        assertTrue(of(text("magnet:?xt=urn:btih:abc")) is ForDownload.Link)
        listOf("Look: https://example.org/a.iso", "https://a.org\nhttps://b.org", "hello", "mailto:a@example.org").forEach { assertNull(of(text(it))) }
        assertTrue(of(file(other, "application/x-bittorrent")) is ForDownload.Torrent)
        assertEquals("a.TORRENT", (of(file(other, "application/octet-stream"), "a.TORRENT") as ForDownload.Torrent).name)
        assertNull(of(file(other, "application/pdf"), "a.pdf"))
        assertNull(of(Intent(Intent.ACTION_SEND_MULTIPLE).setType("*/*")))
    }

    @Test
    fun what_is_opened_is_guarded_as_what_is_shared() {
        fun view(address: String, type: String? = null) = Intent(Intent.ACTION_VIEW).setDataAndType(Uri.parse(address), type)
        assertTrue(of(view("magnet:?xt=urn:btih:abc")) is ForDownload.Link)
        assertNull(of(view("https://example.org/a.iso")))
        assertTrue(of(view("$other", "application/x-bittorrent")) is ForDownload.Torrent)
        // Not a file address, and nothing of Tether's own.
        assertNull(of(view("file:///data/data/app.tether.phone/files/x.torrent", "application/x-bittorrent"), "x.torrent"))
        assertNull(of(view("content://app.tether.phone.files/x", "application/x-bittorrent"), "x.torrent"))
        // For the clipboard both become a share, which is all it knows.
        fun share(opened: Intent) = ForDownload.asShare(of(opened)!!, opened)
        val magnet = share(view("magnet:?xt=urn:btih:abc"))
        assertEquals(Intent.ACTION_SEND to "magnet:?xt=urn:btih:abc", magnet.action to magnet.getStringExtra(Intent.EXTRA_TEXT))
        @Suppress("DEPRECATION")
        assertEquals(other, share(view("$other", "application/x-bittorrent")).getParcelableExtra<Uri>(Intent.EXTRA_STREAM))
        val shared = text("https://example.org/a.iso")
        assertTrue("a share goes on untouched", share(shared) === shared)
    }

    @Test
    fun a_torrent_is_read_only_up_to_the_limit() {
        val most = ForDownload.TORRENT_BYTES
        assertEquals(3, ForDownload.read { ByteArrayInputStream(ByteArray(3)) }!!.size)
        assertEquals(most + 1, ForDownload.read { ByteArrayInputStream(ByteArray(most + 500)) }!!.size)
        assertNull(ForDownload.read { throw SecurityException() })
        val pc = FakeDownloads()
        val look = DownloadLook(pc)
        fun why(content: ByteArray?): String? {
            look.torrent { content }
            val end = System.currentTimeMillis() + 5_000
            while (look.ui.value.why == null && System.currentTimeMillis() < end) Thread.sleep(5)
            return look.ui.value.why
        }
        assertEquals("too_large", why(ByteArray(most + 1)))
        assertEquals("bad_torrent", why(null))
        assertEquals("none of it was sent", 0, pc.torrents.size)
        look.stop()
    }

    private var colors: TetherColors by mutableStateOf(DarkColors)

    private fun save(name: String, themes: List<Pair<String, TetherColors>> = listOf("dark" to DarkColors, "light" to LightColors)) {
        for ((theme, its) in themes) {
            colors = its
            compose.waitForIdle()
            captureScreenRoboImage("${System.getProperty("tether.shots")}/downloads-$name-$theme.png")
        }
    }

    private var what: ForDownload by mutableStateOf(ForDownload.Link("https://example.org/images/ubuntu-26.04-desktop-amd64.iso"))

    @Test
    fun the_question_has_two_answers_or_one() {
        val did = mutableListOf<String>()
        var can by mutableStateOf(true)
        var direction by mutableStateOf(LayoutDirection.Ltr)
        compose.setContent {
            TetherTheme(colors) {
                CompositionLocalProvider(LocalLayoutDirection provides direction) {
                    Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                        ShareSheet(
                            what, "My-PC", { did += "download"; Unit }.takeIf { can }, { did += "clipboard" }, {},
                            why = whyText("off", "My-PC"),
                        )
                    }
                }
            }
        }
        save("share", listOf("dark" to DarkColors, "light" to LightColors, "black" to BlackColors))
        direction = LayoutDirection.Rtl
        save("share-rtl")
        direction = LayoutDirection.Ltr
        can = false
        what = ForDownload.Link("magnet:?xt=urn:btih:abc")
        save("share-off")
        compose.onNodeWithText("Downloads are switched off on My-PC.").assertExists()
        compose.onNodeWithText("Download on My-PC").assertDoesNotExist()
        what = ForDownload.Link("https://example.org/images/ubuntu-26.04-desktop-amd64.iso")
        can = true
        compose.waitForIdle()
        compose.onNodeWithText("example.org/images/ubuntu-26.04-desktop-amd64.iso").assertExists()
        compose.onNodeWithText("Download on My-PC").performClick()
        compose.onNodeWithText("Send to the clipboard").performClick()
        assertEquals(listOf("download", "clipboard"), did)
    }

    private fun question() = compose.setContent {
        TetherTheme(colors) {
            Box(Modifier.fillMaxSize().background(LocalColors.current.window)) { ShareSheet(what, "My-PC", {}, {}, {}) }
        }
    }

    @Test
    fun the_question_with_very_large_text() {
        RuntimeEnvironment.setFontScale(2f)
        question()
        save("share-200")
    }

    @Test
    @Config(qualifiers = "w1318dp-h824dp-xhdpi")
    fun the_question_on_a_tablet() {
        question()
        save("share-tablet")
    }

    @Test
    fun a_pc_that_is_not_there_leaves_the_clipboard() {
        val pc = FakeDownloads()
        val did = mutableListOf<String>()
        compose.setContent {
            TetherTheme(DarkColors) {
                AddDownloadSheet(
                    "My-PC", { DownloadLook(pc) }, begin = { it.link("https://example.org/a.iso") }, link = "https://example.org/a.iso",
                    clipboard = { did += "clipboard" }, added = { did += "added" }, close = { did += "closed" },
                )
            }
        }
        compose.onNodeWithText("My-PC is looking at the link").assertExists()
        pc.answers += Answer.Error(LinkCode.Unreachable)
        val end = System.currentTimeMillis() + 5_000
        while (runCatching { compose.onNodeWithText("Send to the clipboard").assertExists() }.isFailure) {
            check(System.currentTimeMillis() < end)
            Thread.sleep(10)
        }
        compose.onNodeWithText("My-PC did not answer. Try again.").assertExists()
        compose.onNodeWithTag("link").assertTextContains("https://example.org/a.iso")
        compose.onNodeWithText("Send to the clipboard").performClick()
        assertEquals(listOf("clipboard"), did)
        pc.answers += Answer.Ok(DownloadAnswer.Looking)
    }

    @Test
    fun the_switch_in_settings_is_there_only_with_a_pc_that_has_downloads() {
        assertTrue(Settings(compose.activity).prefs.value.tellDownloads)
        val asked = mutableListOf<Boolean>()
        var ui by mutableStateOf(songSettings(wanted = false, allowed = false))
        compose.setContent {
            TetherTheme(colors) {
                Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                    SettingsScreen(ui, SettingsActions(tellDownloads = { asked += it }))
                }
            }
        }
        val row = compose.onNodeWithText("Tell me when a download finishes", substring = true)
        row.assertDoesNotExist()
        ui = ui.copy(tellDownloads = true)
        row.performScrollTo().assertIsOn().performClick()
        assertEquals(listOf(false), asked)
        // The same look as the titles of the other groups.
        save("settings", listOf("dark" to DarkColors, "light" to LightColors, "black" to BlackColors))
    }
}
