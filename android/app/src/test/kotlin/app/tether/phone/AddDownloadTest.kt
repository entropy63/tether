package app.tether.phone

import android.content.ClipData
import android.content.ClipboardManager
import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import app.tether.phone.link.Answer
import app.tether.phone.link.DownloadAnswer
import app.tether.phone.link.DownloadLook
import app.tether.phone.link.LinkCode
import app.tether.phone.link.LookFile
import app.tether.phone.link.LookFolder
import app.tether.phone.link.LookStep
import app.tether.phone.link.LookUi
import app.tether.phone.link.Ticks
import app.tether.phone.ui.Sheet
import app.tether.phone.ui.downloads.AddActions
import app.tether.phone.ui.downloads.AddContent
import app.tether.phone.ui.downloads.AddDownloadSheet
import app.tether.phone.ui.downloads.whyText
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LightColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherColors
import app.tether.phone.ui.theme.TetherTheme
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import org.junit.After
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

/** "Add download": the look on the PC, and the sheet. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class AddDownloadTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val pc = FakeDownloads()
    private val look = DownloadLook(pc, minuteMs = 60_000)
    private val folders = listOf(LookFolder(0, "Downloads"), LookFolder(1, "Videos"), LookFolder(2, "Backup (D:)"))
    private val mb = 1024L * 1024
    private val files = listOf("maps-north.zip" to 1331L, "maps-south.zip" to 1638L, "maps-mountains.zip" to 1536L, "photos-along-the-way.zip" to 2253L, "read-me.txt" to 1L)
        .mapIndexed { n, (name, size) -> LookFile(n, name, "Maps", size * mb) }
    private val maps = DownloadAnswer.Ready("Hiking maps of Europe", files.sumOf { it.size!! }, true, 5, 1, 1, files, folders, false)
    private val plain = DownloadAnswer.Ready("holiday-video.zip", 2355 * mb, false, 1, 1, 1, files.take(1), folders, false)

    @After
    fun stop() = look.stop()

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 10_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what" }
            compose.waitForIdle()
            Thread.sleep(5)
        }
    }
    private fun says(vararg answers: DownloadAnswer) = answers.forEach { pc.answers += Answer.Ok(it) }

    @Test
    fun a_link_is_looked_at_and_downloaded_on_one_connection() {
        assertTrue(pc.opened.isEmpty())
        look.link("https://example.org/a.zip")
        assertEquals(LookStep.Looking, look.ui.value.step)
        says(DownloadAnswer.Look("a3"), DownloadAnswer.Looking, maps)
        until("found") { look.ui.value.step == LookStep.Ready }
        assertEquals(0, look.ui.value.folder)
        look.turn(3)
        look.folder(1)
        look.download()
        says(DownloadAnswer.Added(listOf("x"), 0))
        until("added") { look.ui.value.step == LookStep.Added }
        assertEquals(
            listOf(
                """{"do":"look","link":"https://example.org/a.zip"}""",
                """{"do":"look_result","look":"a3","page":1,"secs":20}""",
                """{"do":"look_result","look":"a3","page":1,"secs":20}""",
                """{"do":"download","look":"a3","folder":1,"files":[0,1,2,4]}""",
            ),
            pc.asks.toList(),
        )
        assertEquals(1, pc.opened.size)
    }

    @Test
    fun closing_ends_a_look_that_still_waits() {
        look.link("magnet:?xt=urn:btih:nobody")
        says(DownloadAnswer.Look("a3"))
        until("it waits") { pc.asks.size == 2 }
        look.stop()
        until("cut") { 1L in pc.cut }
        Thread.sleep(50)
        assertEquals(2, pc.asks.size)
        look.link("https://example.org/again")
        Thread.sleep(50)
        assertEquals("over for good", 1, pc.opened.size)
    }

    @Test
    fun a_failed_look_says_why_and_another_can_begin() {
        look.torrent(ByteArray(7))
        says(DownloadAnswer.No("bad_torrent"))
        until("refused") { look.ui.value.why == "bad_torrent" }
        assertEquals(listOf(7), pc.torrents.toList())
        look.link("https://example.org/missing")
        says(DownloadAnswer.Look("b"), DownloadAnswer.LookFailed("not_found"))
        until("failed") { look.ui.value.why == "not_found" && look.ui.value.step == LookStep.Link }
        look.link("https://example.org/x")
        pc.answers += Answer.Error(LinkCode.Unreachable)
        until("lost") { look.ui.value.why == "no_answer" }
    }

    @Test
    fun the_pc_is_reminded_only_while_somebody_looks() {
        val quick = DownloadLook(pc, minuteMs = 30)
        try {
            quick.link("https://example.org/a.zip")
            says(DownloadAnswer.Look("a3"), maps)
            until("found") { quick.ui.value.step == LookStep.Ready }
            quick.turn(1)
            says(maps, maps)
            until("reminded") { pc.asks.count { it.endsWith("\"secs\":0}") } >= 2 }
            assertTrue("what was ticked stays", 1 !in quick.ui.value.ticks)
            quick.seen = false
            says(maps, maps, maps)
            Thread.sleep(60)
            val asked = pc.asks.size
            Thread.sleep(150)
            assertEquals(asked, pc.asks.size)
            // It was away for too long.
            pc.answers.clear()
            quick.seen = true
            says(DownloadAnswer.No("no_such_look"))
            until("it is over") { quick.ui.value.why == "no_such_look" }
        } finally {
            quick.stop()
        }
    }

    @Test
    fun more_files_come_page_by_page() {
        val one = maps.copy(count = 250, pages = 3, files = (0..99).map { LookFile(it, "$it", "", 1) })
        look.link("https://example.org/many")
        says(DownloadAnswer.Look("m"), one)
        until("found") { look.ui.value.step == LookStep.Ready }
        look.more()
        says(one.copy(page = 2, files = (100..199).map { LookFile(it, "$it", "", 1) }))
        until("the second page") { look.ui.value.found!!.files.size == 200 }
        assertEquals("""{"do":"look_result","look":"m","page":2,"secs":0}""", pc.asks.last())
    }

    @Test
    fun ticks_need_not_know_every_file() {
        assertNull(Ticks().list(200_000))
        assertEquals(listOf(0, 2), Ticks().turned(1).list(3))
        assertEquals(Ticks(), Ticks().turned(1).turned(1))
        assertEquals(listOf(1), Ticks(all = false).turned(1).list(3))
        assertEquals(0, Ticks(all = false).count(5))
        assertEquals(maps.size!! - files[3].size!!, LookUi(LookStep.Ready, maps, Ticks().turned(3)).ticked)
        assertEquals(files[3].size, LookUi(LookStep.Ready, maps, Ticks(false).turned(3)).ticked)
        assertNull(LookUi(LookStep.Ready, maps.copy(size = null)).ticked)
    }

    @Test
    fun only_one_link_is_a_link() {
        listOf("https://example.org/a", " HTTP://example.org ", "magnet:?xt=urn:btih:abc").forEach { assertEquals(it.trim(), DownloadLook.linkIn(it)) }
        listOf("", "example.org", "ftp://example.org", "https://", "https://a.org b", "see https://a.org", "file:///c:/x", "https://a.org/" + "x".repeat(8200))
            .forEach { assertNull(it.take(20), DownloadLook.linkIn(it)) }
    }

    // The sheet.

    @Test
    fun the_clipboard_is_read_only_when_paste_is_tapped() {
        val clipboard = compose.activity.getSystemService(ClipboardManager::class.java)
        clipboard.setPrimaryClip(ClipData.newPlainText("", "https://example.org/files/holiday-video.zip"))
        compose.setContent { TetherTheme(DarkColors) { AddDownloadSheet("My-PC", { look }) {} } }
        compose.waitForIdle()
        compose.onNodeWithText("https://example.org/files/holiday-video.zip").assertDoesNotExist()
        compose.onNodeWithTag("go").assertIsNotEnabled()
        compose.onNodeWithText("Paste").performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("go").performClick()
        compose.onNodeWithText("My-PC is looking at the link").assertExists()
        // The link is still there after a look that failed.
        says(DownloadAnswer.Look("a"), DownloadAnswer.LookFailed("not_found"))
        until("failed") { look.ui.value.why != null }
        compose.waitForIdle()
        compose.onNodeWithText(whyText("not_found", "My-PC")).assertExists()
        compose.onNodeWithTag("link").assertTextContains("https://example.org/files/holiday-video.zip")
    }

    private var ui by mutableStateOf(LookUi())
    private var colors: TetherColors by mutableStateOf(DarkColors)
    private val did = mutableListOf<Any>()

    private fun sheet() = compose.setContent {
        TetherTheme(colors) {
            Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                Sheet({}) {
                    AddContent(
                        ui, TextFieldState("https://example.org/files/holiday-video.zip"), "My-PC",
                        AddActions(turn = { did += it }, folder = { did += "folder $it" }, download = { did += "download" }),
                    )
                }
            }
        }
    }

    private fun save(name: String) = listOf("dark" to DarkColors, "light" to LightColors).forEach { (theme, its) ->
        colors = its
        compose.waitForIdle()
        captureScreenRoboImage("${System.getProperty("tether.shots")}/downloads-$name-$theme.png")
    }

    @Test
    fun a_web_page_or_no_folder_offers_no_download() {
        ui = LookUi(LookStep.Ready, plain.copy(webPage = true), folder = 0)
        sheet()
        compose.onNodeWithTag("go").assertDoesNotExist()
        save("add-web-page")
        ui = LookUi(LookStep.Ready, plain.copy(folders = emptyList()))
        compose.waitForIdle()
        compose.onNodeWithTag("go").assertDoesNotExist()
        save("add-no-folder")
    }

    @Test
    fun as_drawn() {
        sheet()
        save("add-link")
        ui = LookUi(why = "not_found")
        save("add-failed")
        compose.mainClock.autoAdvance = false
        ui = LookUi(LookStep.Looking)
        compose.mainClock.advanceTimeBy(500)
        captureScreenRoboImage("${System.getProperty("tether.shots")}/downloads-add-wait-light.png")
        ui = LookUi(LookStep.Ready, plain, folder = 1)
        compose.mainClock.advanceTimeBy(500)
        compose.mainClock.autoAdvance = true
        save("add-file")
        ui = LookUi(LookStep.Ready, maps, Ticks().turned(3), folder = 0)
        save("add-torrent")
        compose.onNodeWithTag("ticked").assertTextContains("4 of 5 ticked · 4.4 GB")
        compose.onNodeWithText("read-me.txt").performClick()
        compose.onNodeWithText("Videos").performClick()
        compose.onNodeWithTag("go").performClick()
        assertEquals(listOf<Any>(4, "folder 1", "download"), did)
        ui = LookUi(LookStep.Ready, maps, Ticks(all = false), folder = 0)
        compose.waitForIdle()
        compose.onNodeWithTag("go").assertIsNotEnabled()
    }

    @Test
    fun with_very_large_text() {
        RuntimeEnvironment.setFontScale(2f)
        ui = LookUi(LookStep.Ready, maps, Ticks().turned(3), folder = 0)
        sheet()
        save("add-torrent-200")
    }

    @Test
    @Config(qualifiers = "w1318dp-h824dp-xhdpi")
    fun on_a_tablet() {
        ui = LookUi(LookStep.Ready, maps, Ticks().turned(3), folder = 0)
        sheet()
        save("add-torrent-tablet")
    }
}
