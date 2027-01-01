package app.tether.phone

import android.content.ClipData
import android.content.ClipboardManager
import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.LayoutDirection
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
import app.tether.phone.ui.downloads.missingText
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
            // The PC has no time now: that says nothing about the look.
            says(maps, DownloadAnswer.No("busy"), maps)
            until("reminded") { pc.asks.count { it.endsWith("\"secs\":0}") } >= 4 }
            assertTrue("what was ticked stays", 1 !in quick.ui.value.ticks)
            says(DownloadAnswer.No("no_such_look"))
            until("it is over") { quick.ui.value.why == "no_such_look" }
        } finally {
            quick.stop()
        }
    }

    /** As long as the PC keeps a look that nobody asks about: two minutes. */
    @Test
    fun a_look_goes_on_after_a_short_absence_and_ends_with_a_long_one() {
        val away = DownloadLook(pc, minuteMs = 400, soonMs = 1)
        try {
            away.link("magnet:?xt=urn:btih:abc")
            says(DownloadAnswer.Look("a3"))
            until("it looks") { pc.asks.size == 2 }
            away.seen = false
            says(DownloadAnswer.Looking)
            Thread.sleep(100)
            assertEquals("nobody looks, nothing is asked", 2, pc.asks.size)
            away.seen = true
            until("back in time") { pc.asks.size == 3 }
            away.seen = false
            says(DownloadAnswer.Looking)
            until("too long") { away.ui.value.why == "no_such_look" && away.ui.value.step == LookStep.Link }
            assertEquals(3, pc.asks.size)
            assertEquals("its connection is closed", listOf(1L), pc.cut.toList())
            // The same with something found.
            away.seen = true
            away.link("https://example.org/a.zip")
            says(DownloadAnswer.Look("b"), maps)
            until("found") { away.ui.value.step == LookStep.Ready }
            away.seen = false
            until("too long again") { away.ui.value.why == "no_such_look" && 2L in pc.cut }
            assertEquals(5, pc.asks.size)
        } finally {
            away.stop()
        }
    }

    /** The next reminder alone could come after the two minutes are over. */
    @Test
    fun back_from_another_app_the_pc_is_told_at_once() {
        val away = DownloadLook(pc, minuteMs = 60_000, soonMs = 1)
        try {
            away.link("https://example.org/a.zip")
            says(DownloadAnswer.Look("a3"), maps)
            until("found") { away.ui.value.step == LookStep.Ready }
            away.seen = false
            says(maps)
            away.seen = true
            until("told") { pc.asks.size == 3 }
            assertEquals(pc.asks[1].replace("20}", "0}"), pc.asks.last())
            away.seen = true
            Thread.sleep(50)
            assertEquals("nothing was left", 3, pc.asks.size)
        } finally {
            away.stop()
        }
    }

    @Test
    fun a_pc_that_says_at_once_that_it_is_still_looking_is_not_asked_in_a_loop() {
        val slow = DownloadLook(pc, soonMs = 50)
        try {
            says(DownloadAnswer.Look("a3"), *Array(200) { DownloadAnswer.Looking })
            slow.link("magnet:?xt=urn:btih:abc")
            Thread.sleep(500)
            assertTrue("${pc.asks.size}", pc.asks.size in 2..12)
        } finally {
            slow.stop()
        }
    }

    @Test
    fun a_page_of_files_the_pc_has_no_time_for_comes_later_and_costs_no_ticks() {
        val many = DownloadLook(pc, soonMs = 10)
        try {
            val one = maps.copy(count = 150, pages = 2, files = (0..99).map { LookFile(it, "$it", "", 1) })
            many.link("https://example.org/many")
            says(DownloadAnswer.Look("m"), one)
            until("found") { many.ui.value.step == LookStep.Ready }
            many.turn(7)
            many.more()
            says(DownloadAnswer.No("busy"))
            until("said") { many.ui.value.why == "busy" }
            assertEquals(LookStep.Ready, many.ui.value.step)
            assertTrue(7 !in many.ui.value.ticks && many.ui.value.found!!.files.size == 100)
            says(one.copy(page = 2, files = (100..149).map { LookFile(it, "$it", "", 1) }))
            until("there after all") { many.ui.value.found!!.files.size == 150 && many.ui.value.why == null }
            assertTrue(7 !in many.ui.value.ticks)
        } finally {
            many.stop()
        }
    }

    private fun found() {
        look.link("https://example.org/a.zip")
        says(DownloadAnswer.Look("a3"), maps)
        until("found") { look.ui.value.step == LookStep.Ready }
    }

    @Test
    fun still_working_on_it_is_no_error() {
        found()
        look.download()
        says(DownloadAnswer.No("still_working"))
        until("added") { look.ui.value.step == LookStep.Added }
        assertNull(look.ui.value.why)
        assertEquals("""{"do":"download","look":"a3","folder":0}""", pc.asks.last())
    }

    @Test
    fun without_an_answer_it_may_have_been_added() {
        found()
        look.download()
        pc.answers += Answer.Error(LinkCode.Unreachable)
        until("said") { look.ui.value.step == LookStep.Link && look.ui.value.why == DownloadLook.MAYBE_ADDED }
        assertTrue("may have been added" in whyText(look.ui.value.why, "My-PC"))
    }

    @Test
    fun what_could_not_be_added_is_told_of() {
        assertEquals("2 of 5 could not be added", missingText(2, 5))
        assertEquals("This could not be added", missingText(1, 1))
        var closed = 0
        var told = 0
        compose.setContent { TetherTheme(DarkColors) { AddDownloadSheet("My-PC", { look }, added = { told++ }) { closed++ } } }
        found()
        look.download()
        says(DownloadAnswer.Added(listOf("a", "b", "c"), 2))
        until("told") { runCatching { compose.onNodeWithText("2 of 5 could not be added").assertExists() }.isSuccess }
        compose.onNodeWithText("The rest is being downloaded on My-PC.").assertExists()
        assertEquals("it stays until it was read", 0 to 0, closed to told)
        compose.onNodeWithText("Close").performClick()
        assertEquals(1 to 0, closed to told)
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
        // The folder that was chosen is gone on the PC: no other one is taken in its place unasked.
        look.folder(1)
        look.more()
        says(one.copy(page = 3, files = (200..249).map { LookFile(it, "$it", "", 1) }, folders = folders.filter { it.n != 1 }))
        until("the third page") { look.ui.value.found!!.files.size == 250 }
        assertNull(look.ui.value.folder)
    }

    @Test
    fun ticks_need_not_know_every_file() {
        assertNull(Ticks().list(200_000))
        assertEquals(listOf(0, 2), Ticks().turned(1).list(3))
        assertEquals(Ticks(), Ticks().turned(1).turned(1))
        // Ticked one by one until none is left out: all of them.
        assertNull(Ticks(all = false).turned(0).turned(1).list(2))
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

    private fun sheet(direction: LayoutDirection = LayoutDirection.Ltr) = compose.setContent {
        TetherTheme(colors) {
            CompositionLocalProvider(LocalLayoutDirection provides direction) { Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                Sheet({}) {
                    AddContent(
                        ui, TextFieldState("https://example.org/files/holiday-video.zip"), "My-PC",
                        AddActions(turn = { did += it }, folder = { did += "folder $it" }, download = { did += "download" }),
                    )
                }
            } }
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
        ui = LookUi(LookStep.Added, maps, missing = 2, added = 3)
        save("add-missing")
        ui = LookUi(LookStep.Added, plain, missing = 1)
        compose.waitForIdle()
        compose.onNodeWithText("This could not be added").assertExists()
        save("add-missing-one")
    }

    @Test
    fun as_drawn() {
        sheet()
        save("add-link")
        ui = LookUi(why = "not_found")
        save("add-failed")
        compose.mainClock.autoAdvance = false
        ui = LookUi(LookStep.Looking)
        for ((theme, its) in listOf("dark" to DarkColors, "light" to LightColors)) {
            colors = its
            compose.mainClock.advanceTimeBy(500)
            captureScreenRoboImage("${System.getProperty("tether.shots")}/downloads-add-wait-$theme.png")
        }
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
        ui = LookUi(why = "not_found")
        save("add-failed-200")
    }

    @Test
    fun from_right_to_left() {
        ui = LookUi(LookStep.Ready, maps, Ticks().turned(3), folder = 0)
        sheet(LayoutDirection.Rtl)
        save("add-torrent-rtl")
        ui = LookUi()
        save("add-link-rtl")
    }

    @Test
    @Config(qualifiers = "w1318dp-h824dp-xhdpi")
    fun on_a_tablet() {
        ui = LookUi(LookStep.Ready, maps, Ticks().turned(3), folder = 0)
        sheet()
        save("add-torrent-tablet")
    }
}
