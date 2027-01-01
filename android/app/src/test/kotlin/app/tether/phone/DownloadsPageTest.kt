package app.tether.phone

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
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import app.tether.phone.link.After
import app.tether.phone.link.AfterAction
import app.tether.phone.link.AfterPhase
import app.tether.phone.link.AskedPassword
import app.tether.phone.link.Stayed
import app.tether.phone.link.DownloadAsk
import app.tether.phone.link.Answer
import app.tether.phone.link.DeskUi
import app.tether.phone.link.Download
import app.tether.phone.link.DownloadAnswer
import app.tether.phone.link.DownloadLook
import app.tether.phone.link.DownloadState
import app.tether.phone.link.DownloadsAre
import app.tether.phone.link.DownloadsCard
import app.tether.phone.link.DownloadsCardFeed
import app.tether.phone.link.DownloadsDesk
import app.tether.phone.link.DownloadsFeed
import app.tether.phone.link.DownloadsList
import app.tether.phone.link.DownloadsNow
import app.tether.phone.link.LinkCode
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcState
import app.tether.phone.link.Refused
import app.tether.phone.link.Phase
import app.tether.phone.link.Unpack
import app.tether.phone.link.UnpackState
import app.tether.phone.link.finishedOf
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.downloads.DownloadsActions
import app.tether.phone.ui.downloads.DownloadsScreen
import app.tether.phone.ui.downloads.DownloadsTab
import app.tether.phone.ui.downloads.bytesText
import app.tether.phone.ui.downloads.leftText
import app.tether.phone.ui.downloads.ofText
import app.tether.phone.ui.downloads.quiet
import app.tether.phone.ui.downloads.rowText
import app.tether.phone.ui.downloads.speedText
import app.tether.phone.ui.downloads.unbroken
import app.tether.phone.ui.downloads.whyText
import app.tether.phone.ui.home.EditHomeScreen
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeBox
import app.tether.phone.ui.home.HomeLayout
import app.tether.phone.ui.home.HomeLayouts
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.cardText
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.home.rememberDownloadsCard
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LightColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherColors
import app.tether.phone.ui.theme.TetherTheme
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import java.io.File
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

private const val MB = 1024L * 1024
private const val GB = 1024 * MB

/** The box "Downloads" on Home and the page behind it. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class DownloadsPageTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val pc = FakeDownloads()

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 10_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what" }
            compose.waitForIdle()
            Thread.sleep(5)
        }
    }

    private fun gb(it: Double) = (it * GB).toLong()

    private val rows = listOf(
        Download("1", "ubuntu-26.04-desktop-amd64.iso", DownloadState.Downloading, gb(6.0), gb(3.3), (18.4 * MB).toLong(), added = 9),
        Download("2", "Hiking maps of Europe", DownloadState.Downloading, gb(4.4), gb(1.2), (3.1 * MB).toLong(), torrent = true, added = 8),
        Download("3", "holiday-video.zip", DownloadState.Finished, gb(2.3), gb(2.3), unpack = Unpack(UnpackState.Running, 62), added = 7),
        Download("4", "nature-walks-in-spring-complete-collection-version-2.zip", DownloadState.Waiting, gb(3.6), added = 6),
        Download("5", "رحلة العائلة إلى الجبل.mp4", DownloadState.Paused, gb(2.4), gb(0.9), added = 5),
        Download("6", "city-sounds-recording.flac", DownloadState.Failed, gb(1.8), 610 * MB, why = "not_found", added = 4),
        Download("7", "no-size.bin", DownloadState.Downloading, null, 12 * MB, MB, added = 3),
    )
    private val done = listOf(
        Download("a", "holiday-photos.zip", DownloadState.Finished, gb(1.4), gb(1.4), canUnpack = true, added = 3),
        Download("b", "walking-guide.pdf", DownloadState.Finished, 48 * MB, 48 * MB, added = 2),
        Download("c", "garden-plans.zip", DownloadState.Finished, 220 * MB, 220 * MB, torrent = true, uploading = true, upSpeed = MB, added = 1),
    )
    private val list = DownloadsList(DownloadsAre.Listed, rows = rows.associateBy { it.id }, finished = 3, after = After(can = true))
    private val card = DownloadsCard(1, DownloadsAre.Listed, downloading = 2, percent = 43, speed = 22544384)

    // Words.

    @Test
    fun sizes_and_times_read_as_drawn() {
        assertEquals(listOf("0 B", "4 KB", "48 MB", "1.4 GB", "6.0 GB"), listOf(0L, 4096, 48 * MB, gb(1.4), 6 * GB).map(::bytesText))
        assertEquals(listOf("21.5 MB/s", "512 KB/s", "1.0 MB/s"), listOf(22544384L, 512 * 1024, MB).map(::speedText))
        assertEquals("3.3 of 6.0 GB", ofText(gb(3.3), gb(6.0)))
        assertEquals("610 MB of 1.8 GB", ofText(610 * MB, gb(1.8)))
        assertEquals(
            listOf("40 s left", "1 min left", "2 min left", "1 h left", "3 h 10 min left", "3 days left"),
            listOf(40L, 60, 61, 3600, 3 * 3600 + 600, 3 * 86400).map(::leftText),
        )
        assertEquals(
            listOf(
                "" to "3.3 of 6.0 GB · 18.4 MB/s · 3 min left", "" to "1.2 of 4.4 GB · 3.1 MB/s · 18 min left",
                "Unpacking" to "62%", "Waiting" to "3.6 GB", "Paused" to "922 MB of 2.4 GB",
                "Failed" to "at 610 MB of 1.8 GB", "" to "12 MB · 1.0 MB/s",
            ),
            rows.map(::rowText),
        )
    }

    @Test
    fun in_very_large_text_a_number_keeps_its_unit() {
        assertEquals("922\u00A0MB of 2.4\u00A0GB", unbroken("922 MB of 2.4 GB"))
        assertEquals("18.4\u00A0MB/\u2060s · 3\u00A0h 10\u00A0min left", unbroken("18.4 MB/s · 3 h 10 min left"))
        assertEquals("40\u00A0s left", unbroken("40 s left"))
    }

    /** Every code in the contract's own list has words of its own. */
    @Test
    fun every_code_has_its_words() {
        val doc = generateSequence(File("").absoluteFile) { it.parentFile }.map { File(it, "docs/downloads.md") }.first { it.exists() }
        val part = doc.readText().substringAfter("## All codes of `why`").substringBefore("\n## ").substringAfter("- From Tether")
        val codes = Regex("`([a-z_]+)`").findAll(part).map { it.groupValues[1] }.toSet() - setOf("start", "unknown")
        assertTrue("${codes.size}", codes.size > 45)
        val other = "Something went wrong on My-PC."
        assertEquals(other, whyText("unknown", "My-PC"))
        assertEquals(other, whyText("brand_new", "My-PC"))
        assertEquals(other, whyText(null, "My-PC"))
        val words = codes.associateWith { whyText(it, "My-PC") }
        assertEquals(emptyList<String>(), words.filterValues { it == other }.keys.toList())
        assertEquals(codes.size, words.values.toSet().size)
    }

    @Test
    fun each_quiet_state_has_its_own_words() {
        fun of(are: DownloadsAre, starting: Boolean = false) = quiet(DownloadsList(are, starting), DeskUi(), "My-PC", true)!!
        val all = DownloadsAre.entries.map { of(it) } + of(DownloadsAre.NotRunning, true) +
            quiet(null, DeskUi(), "My-PC", true)!! + quiet(list, DeskUi(), "My-PC", false)!!
        assertEquals(all.size, all.map { it.title }.toSet().size)
        assertEquals(listOf("Gopeed Custom is not running"), all.filter { it.canStart }.map { it.title })
        assertNull(quiet(list, DeskUi(), "My-PC", true))
        val short = DownloadsAre.entries.map { cardText(DownloadsCard(1, it)) } + cardText(null)
        assertEquals(short.size, short.toSet().size)
    }

    @Test
    fun one_that_has_just_finished_is_there_once() {
        val new = Download("n", "n", DownloadState.Finished, added = 9)
        val all = list.with(new).with(done[0].copy(uploading = true))
        assertEquals(listOf("n", "a", "b", "c"), finishedOf(all, done).map { it.id })
        assertTrue(finishedOf(all, done)[1].uploading)
        // One of long ago can be told of at any time: it does not stand where the new ones do.
        fun old(id: String, at: Long) = Download(id, id, DownloadState.Finished, finished = at)
        val pages = listOf(old("x", 30), old("y", 20))
        val told = list.with(DownloadsNow(2, DownloadsAre.Listed, rows = listOf(old("late", 5), old("new", 40), old("between", 25))))
        assertEquals(listOf("new", "x", "between", "y", "late"), finishedOf(told, pages).map { it.id })
        assertEquals(listOf("new", "between", "late"), finishedOf(told, emptyList()).map { it.id })
        // It is being unpacked: it stands with the others now.
        assertEquals(listOf("b", "c"), finishedOf(list.with(done[0].copy(unpack = Unpack(UnpackState.Waiting))), done).map { it.id })
    }

    @Test
    fun the_card_counts_the_finished_ones_when_the_pc_does() {
        val quiet = DownloadsCard(1, DownloadsAre.Listed)
        assertEquals("Nothing downloading", cardText(quiet))
        assertEquals("Nothing downloading", cardText(quiet.copy(finished = 0)))
        val many = quiet.copy(failed = 2, paused = 1, finished = 9)
        assertEquals("Nothing downloading · 2 failed · 1 paused · 9 finished", cardText(many))
        assertEquals("in half a row", "Nothing downloading · 2 failed", cardText(many, short = true))
        assertEquals("Nothing downloading · 3 finished", cardText(quiet.copy(finished = 3)))
        assertEquals("Nothing downloading · 1 failed · 3 finished", cardText(quiet.copy(finished = 3, failed = 1)))
        assertEquals("2 downloading", cardText(card.copy(finished = 3)))
    }

    // Home.

    @Test
    fun the_box_is_there_only_when_the_pc_shows_its_downloads() {
        fun ui(downloads: Boolean?) = PcState(downloads = downloads).let { homeUi(LinkUi(Phase.Online, "My-PC", it, it)) }
        assertEquals(listOf(false, false, true), listOf(null, false, true).map { HomeBox.Downloads in ui(it).boxes })
        // An arrangement from before gets it at its usual place.
        val before = HomeLayout.ONE.encode().replace(",downloads=wide", "")
        assertTrue("downloads" !in before)
        assertEquals(HomeLayout.ONE, HomeLayout.decode(before, HomeLayout.ONE))
        assertEquals(HomeLayout.TWO, HomeLayout.decode(HomeLayout.TWO.encode().replace(",downloads=wide", ""), HomeLayout.TWO))
    }

    @Test
    fun home_asks_only_while_the_box_is_seen() {
        var on by mutableStateOf(false)
        compose.setContent { rememberDownloadsCard(on) { DownloadsCardFeed(pc, longArrayOf(20), 1) } }
        compose.waitForIdle()
        Thread.sleep(50)
        assertEquals("box off Home: no calls", 0, pc.opened.size + pc.cards.size)
        on = true
        until("asked") { pc.cards.size == 1 }
        compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        until("the app is left") { 1L in pc.cut }
        compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        until("asked again") { pc.cards.size == 2 }
        on = false
        until("taken off Home") { 2L in pc.cut }
        Thread.sleep(50)
        assertEquals(2, pc.cards.size)
        assertEquals(0, pc.waits.size)
    }

    // The page.

    private fun link(downloads: Boolean?) = PcState(downloads = downloads).let { LinkUi(Phase.Online, "My-PC", it, it) }

    @Test
    fun the_page_asks_only_while_it_is_seen_and_steers() {
        var link by mutableStateOf(link(null))
        var here by mutableStateOf(true)
        compose.setContent {
            TetherTheme(DarkColors) {
                if (here) DownloadsTab(link, { DownloadsDesk(pc, DownloadsFeed(pc, longArrayOf(20), 1)) }, { DownloadLook(pc) }) {}
            }
        }
        compose.waitForIdle()
        Thread.sleep(50)
        assertEquals("an older PC: no calls", 0, pc.opened.size)
        link = link(true)
        pc.lists += Answer.Ok(DownloadsNow(1, DownloadsAre.Listed, full = true, rows = rows, finished = 3))
        pc.answers += Answer.Ok(DownloadAnswer.FinishedPage(1, 1, 3, done))
        until("the finished ones") { runCatching { compose.onNodeWithText("walking-guide.pdf").assertExists() }.isSuccess }
        assertEquals(listOf("""{"do":"finished","page":1}"""), pc.asks.toList())

        val pause = compose.onNodeWithContentDescription("Pause ubuntu-26.04-desktop-amd64.iso")
        pause.assertHeightIsAtLeast(48.dp).performClick()
        until("asked") { pc.asks.size == 2 }
        assertEquals("""{"do":"pause","id":"1"}""", pc.asks[1])
        pause.assertIsNotEnabled()
        pc.answers += Answer.Ok(DownloadAnswer.Row(rows[0].copy(state = DownloadState.Paused)))
        until("paused") { runCatching { compose.onNodeWithContentDescription("Resume ubuntu-26.04-desktop-amd64.iso").assertExists() }.isSuccess }
        compose.onNodeWithContentDescription("Try again city-sounds-recording.flac").performClick()
        pc.answers += Answer.Ok(DownloadAnswer.No("busy"))
        until("refused") { runCatching { compose.onNodeWithText(whyText("busy", "My-PC")).assertExists() }.isSuccess }

        here = false
        until("both cut") { pc.cut.toSet() == pc.opened.toSet() }
        val asked = pc.waits.size
        Thread.sleep(60)
        assertEquals("page closed: no calls", asked, pc.waits.size)
        assertEquals(0, pc.cards.size)
    }

    // The sheets.

    private val did = mutableListOf<String>()
    private var ui by mutableStateOf(DeskUi(finished = done))
    private fun sheets(only: DownloadsList = list) {
        shown = only
        compose.setContent {
            TetherTheme(colors) {
                CompositionLocalProvider(LocalLayoutDirection provides direction) { Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                    DownloadsScreen(
                        shown, ui, "My-PC", true,
                        DownloadsActions(
                            act = { _, ask -> did += ask.json() }, after = { did += it.wire },
                            said = { ui = ui.copy(refused = null) },
                        ),
                    )
                } }
            }
        }
    }
    private var direction = LayoutDirection.Ltr
    private fun tap(text: String) {
        compose.onNodeWithText(text).performClick()
        compose.waitForIdle()
    }

    @Test
    fun a_finished_archive_can_be_unpacked_or_removed() {
        sheets()
        tap("holiday-photos.zip")
        tap("Unpack")
        tap("Unpack and delete")
        assertEquals(listOf("""{"do":"unpack","id":"a","delete":false}""", """{"do":"unpack","id":"a","delete":true}"""), did)
        // It needs a password, in the same sheet.
        ui = ui.copy(asked = AskedPassword("a", delete = true, wrong = false))
        compose.onNodeWithText("The archive needs a password.").assertExists()
        compose.onNodeWithTag("password").performTextInput("tulip")
        tap("Unpack and delete")
        assertEquals("""{"do":"unpack","id":"a","delete":true,"password":"tulip"}""", did.last())
        ui = ui.copy(asked = AskedPassword("a", delete = true, wrong = true))
        compose.onNodeWithText("The password is wrong. Try another one.").assertExists()
        did.clear()
        compose.onNodeWithTag("password").performTextInput("")
        compose.onNodeWithText("Unpack and delete").assertIsNotEnabled()
        ui = ui.copy(asked = null)
        // The file goes only after a question.
        tap("Delete the file too")
        assertEquals(emptyList<String>(), did)
        compose.onNodeWithText("holiday-photos.zip (1.4 GB) goes to the Recycle Bin on My-PC and leaves the list.").assertExists()
        compose.onNodeWithTag("confirm").performClick()
        assertEquals(listOf("""{"do":"remove_file","id":"a"}"""), did)
    }

    @Test
    fun a_plain_file_has_no_unpack_and_one_that_uploads_can_be_paused() {
        sheets()
        tap("walking-guide.pdf")
        compose.onNodeWithText("Unpack").assertDoesNotExist()
        compose.onNodeWithText("Pause").assertDoesNotExist()
        tap("Remove from the list")
        tap("garden-plans.zip")
        tap("Pause")
        assertEquals(listOf("""{"do":"remove","id":"b"}""", """{"do":"pause","id":"c"}"""), did)
    }

    @Test
    fun an_unfinished_one_can_only_be_cancelled_with_its_file() {
        sheets()
        tap("ubuntu-26.04-desktop-amd64.iso")
        compose.onNodeWithTag("main").performClick()
        compose.onNodeWithText("Remove from the list").assertDoesNotExist()
        compose.onNodeWithText("Delete the file too").assertDoesNotExist()
        tap("Cancel download")
        compose.onNodeWithText("What has arrived goes to the Recycle Bin on My-PC.").assertExists()
        assertEquals(listOf("""{"do":"pause","id":"1"}"""), did)
        compose.onNodeWithTag("confirm").performClick()
        assertEquals("""{"do":"cancel","id":"1"}""", did.last())
        tap("city-sounds-recording.flac")
        compose.onNodeWithText(whyText("not_found", "My-PC")).assertExists()
        compose.onNodeWithTag("main").performClick()
        assertEquals("""{"do":"try_again","id":"6"}""", did.last())
    }

    private val keeps = list.copy(canKeep = true)

    /** The wrong word deletes a file. */
    @Test
    fun an_unfinished_one_can_leave_the_list_with_or_without_its_file() {
        sheets(keeps)
        val names = mapOf("1" to "ubuntu-26.04-desktop-amd64.iso", "4" to rows[3].name, "5" to rows[4].name, "6" to "city-sounds-recording.flac")
        for ((id, name) in names) {
            did.clear()
            compose.onNodeWithTag("finished").performScrollToNode(hasText(name))
            tap(name)
            compose.onNodeWithText("Cancel download").assertDoesNotExist()
            compose.onNodeWithText("What is already downloaded stays on My-PC.").assertExists()
            tap("Remove from the list")
            assertEquals(listOf("""{"do":"cancel","id":"$id","keep":true}"""), did)
            compose.onNodeWithText("Delete the file too").assertDoesNotExist()
            did.clear()
            tap(name)
            tap("Delete the file too")
            assertEquals("only after a question", emptyList<String>(), did)
            compose.onNodeWithTag("confirm").performClick()
            assertEquals(listOf("""{"do":"cancel","id":"$id"}"""), did)
            compose.waitForIdle()
        }
        // A finished one has words of its own.
        did.clear()
        compose.onNodeWithTag("finished").performScrollToNode(hasText("walking-guide.pdf"))
        tap("walking-guide.pdf")
        tap("Remove from the list")
        assertEquals(listOf("""{"do":"remove","id":"b"}"""), did)
    }

    @Test
    fun the_choice_to_keep_the_file_goes_when_the_pc_no_longer_has_it() {
        sheets(keeps)
        tap("ubuntu-26.04-desktop-amd64.iso")
        compose.onNodeWithText("Remove from the list").assertExists()
        shown = list
        compose.waitForIdle()
        compose.onNodeWithText("Remove from the list").assertDoesNotExist()
        compose.onNodeWithText("Cancel download").assertExists()
        shown = keeps
        compose.waitForIdle()
        // It finishes while the question stands there: then it is a whole file that goes.
        tap("Delete the file too")
        compose.onNodeWithText("What has arrived of ubuntu-26.04-desktop-amd64.iso (3.3 GB) goes to the Recycle Bin on My-PC, and it leaves the list.").assertExists()
        shown = keeps.with(rows[0].copy(state = DownloadState.Finished, done = gb(6.0)))
        compose.waitForIdle()
        compose.onNodeWithText("ubuntu-26.04-desktop-amd64.iso (6.0 GB) goes to the Recycle Bin on My-PC and leaves the list.").assertExists()
        compose.onNodeWithTag("confirm").performClick()
        assertEquals(listOf("""{"do":"remove_file","id":"1"}"""), did)
    }

    @Test
    fun a_file_that_could_not_be_kept_is_not_deleted_instead() {
        val desk = DownloadsDesk(pc, DownloadsFeed(pc, longArrayOf(20), 1))
        try {
            val can = Answer.Ok(DownloadsNow(1, DownloadsAre.Listed, full = true, canKeep = true))
            // The list on the screen was of a PC that can. The one that is there now would delete the file.
            for (older in listOf(DownloadsNow(1, DownloadsAre.Listed, full = true), DownloadsNow(1, DownloadsAre.NotRunning))) {
                pc.lists += Answer.Ok(older)
                desk.act("1", DownloadAsk.cancelAndKeep("1"))
                until("not even asked") { desk.ui.value.refused == Refused("cannot_keep", "1") }
                desk.forget()
            }
            pc.lists += Answer.Error(LinkCode.Unreachable)
            desk.act("1", DownloadAsk.cancelAndKeep("1"))
            until("nobody there") { desk.ui.value.refused == Refused("no_answer", "1") }
            assertEquals(emptyList<String>(), pc.asks.toList())
            pc.lists += can
            desk.act("1", DownloadAsk.cancelAndKeep("1"))
            pc.answers += Answer.Ok(DownloadAnswer.No("unsupported"))
            until("refused") { desk.ui.value.refused == Refused("cannot_keep", "1") }
            assertEquals("Gopeed Custom cannot leave the file on My-PC now, so nothing was removed.", whyText("cannot_keep", "My-PC"))
            pc.lists += can
            desk.act("1", DownloadAsk.cancelAndKeep("1"))
            pc.answers += Answer.Error(LinkCode.Unreachable)
            until("not answered") { desk.ui.value.refused == Refused("no_answer", "1") }
            Thread.sleep(50)
            assertEquals(List(2) { """{"do":"cancel","id":"1","keep":true}""" }, pc.asks.toList())
            assertTrue("each time anew", pc.waits.all { it.second == 0L })
        } finally {
            desk.stop()
        }
    }

    @Test
    fun what_happens_when_all_finish_is_chosen_and_cancelled() {
        sheets()
        compose.onNodeWithTag("after").performScrollTo().performClick()
        compose.waitForIdle()
        tap("Put My-PC to sleep")
        shown = list.copy(after = After(true, AfterAction.Sleep, AfterPhase.Counting, seconds = 42))
        compose.onNodeWithText("My-PC goes to sleep in 42 s").assertExists()
        tap("Cancel")
        assertEquals(listOf("sleep", "nothing"), did)
    }

    @Test
    fun files_that_stayed_are_told_of() {
        ui = ui.copy(stayed = Stayed(2, "in_use"))
        sheets()
        compose.onNodeWithText("2 files stayed on My-PC. Another program is using the file.").assertExists()
    }

    @Test
    fun the_desk_asks_for_the_password_and_drops_what_is_removed() {
        val desk = DownloadsDesk(pc, DownloadsFeed(pc, longArrayOf(20), 1))
        desk.start()
        pc.lists += Answer.Ok(DownloadsNow(1, DownloadsAre.Listed, full = true, rows = rows + done, finished = 3))
        until("the list") { desk.list.value != null }
        pc.answers += Answer.Ok(DownloadAnswer.No("needs_password"))
        desk.act("a", DownloadAsk.unpack("a", true))
        until("asked") { desk.ui.value.asked == AskedPassword("a", delete = true, wrong = false) }
        assertNull(desk.ui.value.refused)
        pc.answers += Answer.Ok(DownloadAnswer.No("wrong_password"))
        desk.act("a", DownloadAsk.unpack("a", true, "x"))
        until("asked again") { desk.ui.value.asked?.wrong == true }
        pc.answers += Answer.Ok(DownloadAnswer.Row(done[0].copy(unpack = Unpack(UnpackState.Running, 1))))
        desk.act("a", DownloadAsk.unpack("a", true, "y"))
        until("it unpacks") { desk.ui.value.asked == null && desk.list.value!!.rows["a"]!!.unpacking }
        pc.answers += Answer.Ok(DownloadAnswer.Removed(0, 1, false, "in_use"))
        desk.act("b", DownloadAsk.removeFile("b"))
        until("gone") { "b" !in desk.list.value!!.rows && desk.ui.value.stayed == Stayed(1, "in_use") }
        pc.answers += Answer.Ok(DownloadAnswer.No("still_working"))
        desk.act("1", DownloadAsk.cancel("1"))
        until("answered") { desk.ui.value.busy.isEmpty() }
        assertNull("no error", desk.ui.value.refused)
        pc.answers += Answer.Ok(DownloadAnswer.No("busy"))
        desk.act("2", DownloadAsk.pause("2"))
        until("refused, and it is known for which one") { desk.ui.value.refused == Refused("busy", "2") }
        desk.stop()
        until("cut") { pc.cut.toSet() == pc.opened.toSet() }
    }

    @Test
    fun the_countdown_is_cancelled_while_a_big_file_is_still_deleted() {
        val pc = FakeDownloads()
        val desk = DownloadsDesk(pc)
        desk.act("a", DownloadAsk.removeFile("a"))
        until("it is being deleted") { pc.asks.size == 1 }
        desk.after(AfterAction.Nothing)
        until("asked at once") { pc.asks.size == 2 }
        assertTrue(desk.ui.value.choosing)
        assertEquals("""{"do":"after","action":"nothing"}""", pc.asks.last())
        assertEquals("on a connection of its own", 2, pc.opened.size)
        desk.stop()
        until("cut") { pc.cut.toSet() == pc.opened.toSet() }
    }

    @Test
    fun a_page_of_finished_ones_that_fails_is_asked_for_again() {
        val pc = FakeDownloads()
        val desk = DownloadsDesk(pc, retryMs = 20)
        pc.answers += Answer.Ok(DownloadAnswer.No("busy"))
        pc.answers += Answer.Ok(DownloadAnswer.FinishedPage(1, 1, 1, listOf(Download("f", "f", DownloadState.Finished))))
        desk.heard(DownloadsList(DownloadsAre.Listed, finished = 1))
        until("it is there") { desk.ui.value.finished.map { it.id } == listOf("f") }
        assertEquals(2, pc.asks.size)
        desk.stop()
    }

    /** One left and another finished in the same moment: their number says nothing. */
    @Test
    fun the_pages_are_loaded_again_only_when_they_can_be_other_ones() {
        val pc = FakeDownloads()
        val desk = DownloadsDesk(pc)
        fun page(vararg ids: String) = Answer.Ok(DownloadAnswer.FinishedPage(1, 1, 2, ids.map { Download(it, it, DownloadState.Finished) }))
        val first = list.copy(finished = 2, whole = 1)
        pc.answers += page("a", "b")
        desk.heard(first)
        until("loaded") { desk.ui.value.finished.size == 2 }
        desk.heard(first)
        // One that downloaded was cancelled: no page has it.
        val without = first.with(DownloadsNow(2, DownloadsAre.Listed, gone = listOf("1"), finished = 2))
        desk.heard(without)
        val swapped = without.with(DownloadsNow(3, DownloadsAre.Listed, rows = listOf(Download("n", "n", DownloadState.Finished, added = 99)), gone = listOf("a"), finished = 2))
        assertEquals("gone from the page at once", listOf("n", "b"), finishedOf(swapped, desk.ui.value.finished).map { it.id })
        pc.answers += page("n", "b")
        desk.heard(swapped)
        until("loaded again") { desk.ui.value.finished.map { it.id } == listOf("n", "b") }
        assertEquals(2, pc.asks.size)
        // Told whole again, as after a lost connection: anything may have happened meanwhile.
        pc.answers += page("n", "c")
        desk.heard(swapped.with(DownloadsNow(1, DownloadsAre.Listed, full = true, finished = 2)))
        until("and again") { desk.ui.value.finished.map { it.id } == listOf("n", "c") }
        assertEquals(3, pc.asks.size)
        desk.stop()
    }

    @Test
    fun a_countdown_can_be_stopped_over_an_empty_list_too() {
        ui = DeskUi()
        sheets(DownloadsList(DownloadsAre.Listed, after = After(true, AfterAction.ShutDown, AfterPhase.Counting, seconds = 42)))
        compose.onNodeWithText("Nothing downloaded yet").assertExists()
        compose.onNodeWithText("My-PC shuts down in 42 s").assertExists()
        tap("Cancel")
        assertEquals(listOf("nothing"), did)
        save("counting-empty")
        // The program has ended meanwhile: nothing counts.
        shown = shown!!.copy(are = DownloadsAre.NotRunning)
        compose.onNodeWithText("Cancel").assertDoesNotExist()
    }

    @Test
    fun what_was_refused_is_told_where_it_belongs_and_not_for_ever() {
        sheets()
        tap("ubuntu-26.04-desktop-amd64.iso")
        ui = ui.copy(refused = Refused("busy", "2"))
        compose.waitForIdle()
        fun told() = compose.onAllNodesWithText(whyText("busy", "My-PC")).fetchSemanticsNodes().size
        assertEquals("on the page, not in the sheet of another one", 1, told())
        compose.onNodeWithTag("sheet said").assertDoesNotExist()
        ui = ui.copy(refused = Refused("busy", "1"))
        compose.onNodeWithTag("sheet said").assertExists()
        assertEquals(1, told())
        ui = ui.copy(refused = Refused("busy", "2"))
        compose.waitForIdle()
        assertEquals(1, told())
        compose.mainClock.advanceTimeBy(13_000)
        compose.waitForIdle()
        assertEquals(0, told())
    }

    /** To copy the password of an archive, the app is left for a moment. */
    @Test
    fun a_sheet_is_still_open_after_a_look_at_another_app() {
        var link by mutableStateOf(link(true))
        compose.setContent {
            TetherTheme(DarkColors) { DownloadsTab(link, { DownloadsDesk(pc, DownloadsFeed(pc, longArrayOf(20), 1)) }, { DownloadLook(pc) }) {} }
        }
        pc.lists += Answer.Ok(DownloadsNow(1, DownloadsAre.Listed, full = true, rows = rows, finished = 3))
        pc.answers += Answer.Ok(DownloadAnswer.FinishedPage(1, 1, 3, done))
        fun there(text: String) = runCatching { compose.onNodeWithText(text).assertExists() }.isSuccess
        until("the finished ones") { there("holiday-photos.zip") }
        tap("holiday-photos.zip")
        tap("Unpack")
        pc.answers += Answer.Ok(DownloadAnswer.No("needs_password"))
        until("asked") { there("The archive needs a password.") }

        compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        until("both cut") { pc.cut.toSet() == pc.opened.toSet() }
        link = link.copy(phase = Phase.Connecting)
        compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        compose.waitForIdle()
        // It waits for the PC, and nothing can be pressed meanwhile.
        compose.onNodeWithText("Remove from the list").assertIsNotEnabled()
        link = link(true)
        pc.lists += Answer.Ok(DownloadsNow(1, DownloadsAre.Listed, full = true, rows = rows, finished = 3))
        pc.answers += Answer.Ok(DownloadAnswer.FinishedPage(1, 1, 3, done))
        until("it can go on") { runCatching { compose.onNodeWithText("Remove from the list").assertIsEnabled() }.isSuccess }
        compose.onNodeWithText("The archive needs a password.").assertExists()
        // Another program has removed it: there is nothing to do with it any more.
        pc.lists += Answer.Ok(DownloadsNow(2, DownloadsAre.Listed, gone = listOf("a"), finished = 2))
        until("closed") { !there("Remove from the list") }
    }

    // Pictures.

    private var colors: TetherColors by mutableStateOf(DarkColors)
    private var shown by mutableStateOf<DownloadsList?>(list)
    private var editing by mutableStateOf(false)
    private var layouts by mutableStateOf(HomeLayouts())

    private fun save(name: String, black: Boolean = false) {
        listOf("dark" to DarkColors, "light" to LightColors, "black" to BlackColors).filter { black || it.first != "black" }.forEach { (theme, its) ->
            colors = its
            compose.waitForIdle()
            captureScreenRoboImage("${System.getProperty("tether.shots")}/downloads-$name-$theme.png")
        }
    }

    private fun page(direction: LayoutDirection = LayoutDirection.Ltr) = compose.setContent {
        TetherTheme(colors) {
            CompositionLocalProvider(LocalLayoutDirection provides direction) {
                Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                    WithBottomBar(Tab.Home, {}) {
                        DownloadsScreen(shown, DeskUi(finished = done), "My-PC", true, DownloadsActions())
                    }
                }
            }
        }
    }

    private fun home() = compose.setContent {
        val state = SampleState.copy(downloads = true)
        val ui = homeUi(LinkUi(Phase.Online, "My-PC", state, state))
        TetherTheme(colors) {
            Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                if (editing) EditHomeScreen(ui, layouts, {}, {}, downloads = card)
                else WithBottomBar(Tab.Home, {}) { HomeScreen(ui, HomeActions(), layouts = layouts, downloads = card) }
            }
        }
    }

    @Test
    fun home_on_a_phone() {
        home()
        compose.onNodeWithTag("downloads").performScrollTo()
        compose.onNodeWithText("2 downloading · 43% done").assertExists()
        save("home-wide", black = true)
        layouts = HomeLayouts().run { copy(one = one.resized(HomeBox.Downloads, false)) }
        compose.waitForIdle()
        compose.onNodeWithTag("downloads").performScrollTo()
        save("home-small")
        editing = true
        save("home-edit")
    }

    @Test
    @Config(qualifiers = "w1318dp-h824dp-xhdpi")
    fun home_on_a_tablet() {
        home()
        save("home-tablet")
        editing = true
        save("home-edit-tablet")
    }

    @Test
    fun page_on_a_phone() {
        page()
        save("page", black = true)
        shown = DownloadsList(DownloadsAre.NotRunning)
        save("not-running")
        shown = DownloadsList(DownloadsAre.Off)
        save("off")
        shown = DownloadsList(DownloadsAre.Listed)
        save("nothing-yet")
        for (are in listOf(DownloadsAre.NoGopeed, DownloadsAre.NoAnswer, DownloadsAre.DoorClosed)) {
            shown = DownloadsList(are)
            save(are.wire.replace('_', '-'))
        }
        shown = DownloadsList(DownloadsAre.NotRunning, starting = true)
        save("starting")
    }

    @Test
    fun sheets_on_a_phone() {
        sheets()
        tap("holiday-photos.zip")
        save("sheet-archive", black = true)
        ui = ui.copy(asked = AskedPassword("a", delete = false, wrong = true))
        save("sheet-password")
        ui = ui.copy(asked = null)
        tap("Delete the file too")
        save("sheet-delete")
    }

    @Test
    fun sheet_of_one_that_downloads() {
        sheets()
        tap("ubuntu-26.04-desktop-amd64.iso")
        save("sheet-running")
        tap("Cancel download")
        save("sheet-cancel")
    }

    /** As drawn: for a PC that can leave the file where it is. */
    @Test
    fun sheet_with_two_ways_to_remove() {
        sheets(keeps)
        tap("ubuntu-26.04-desktop-amd64.iso")
        save("sheet-keep", black = true)
        tap("Delete the file too")
        save("sheet-keep-delete")
        tap("Cancel")
        compose.onNodeWithText("Delete the file too").assertExists()
    }

    @Test
    fun sheet_with_two_ways_to_remove_and_very_large_text() {
        RuntimeEnvironment.setFontScale(2f)
        sheets(keeps)
        tap("ubuntu-26.04-desktop-amd64.iso")
        save("sheet-keep-200")
    }

    @Test
    fun sheets_of_an_unfinished_one_from_right_to_left() {
        direction = LayoutDirection.Rtl
        sheets(keeps)
        tap("ubuntu-26.04-desktop-amd64.iso")
        save("sheet-keep-rtl")
        shown = list
        compose.waitForIdle()
        save("sheet-running-rtl")
    }

    @Test
    @Config(qualifiers = "w1318dp-h824dp-xhdpi")
    fun sheets_of_an_unfinished_one_on_a_tablet() {
        sheets(keeps)
        tap("ubuntu-26.04-desktop-amd64.iso")
        save("sheet-keep-tablet")
        shown = list
        compose.waitForIdle()
        save("sheet-running-tablet")
    }

    @Test
    fun sheet_when_all_finish() {
        sheets(list.copy(after = After(true, AfterAction.Sleep, AfterPhase.Counting, 42)))
        save("counting")
        compose.onNodeWithTag("after").performScrollTo().performClick()
        save("sheet-after")
    }

    @Test
    fun page_with_very_large_text() {
        RuntimeEnvironment.setFontScale(2f)
        page()
        save("page-200")
        compose.onNodeWithTag("finished").performScrollToNode(hasText("walking-guide.pdf"))
        save("page-200-end")
    }

    @Test
    fun the_rest_with_very_large_text() {
        RuntimeEnvironment.setFontScale(2f)
        sheets()
        tap("ubuntu-26.04-desktop-amd64.iso")
        save("sheet-running-200")
        tap("Cancel download")
        save("sheet-cancel-200")
    }

    @Test
    fun home_with_very_large_text() {
        RuntimeEnvironment.setFontScale(2f)
        home()
        // To the box after it, so that the bar below covers neither.
        compose.onNodeWithText("30 min").performScrollTo()
        save("home-200")
        layouts = HomeLayouts().run { copy(one = one.resized(HomeBox.Downloads, false)) }
        compose.waitForIdle()
        compose.onNodeWithText("30 min").performScrollTo()
        save("home-small-200")
    }

    @Test
    fun a_sheet_from_right_to_left() {
        direction = LayoutDirection.Rtl
        sheets()
        tap("holiday-photos.zip")
        save("sheet-archive-rtl")
    }

    @Test
    fun page_from_right_to_left() {
        page(LayoutDirection.Rtl)
        val name = compose.onNodeWithText("holiday-video.zip", useUnmergedTree = true).getUnclippedBoundsInRoot()
        val button = compose.onNodeWithContentDescription("Pause ubuntu-26.04-desktop-amd64.iso").getUnclippedBoundsInRoot()
        assertTrue(button.left < name.left)
        save("page-rtl")
    }

    @Test
    @Config(qualifiers = "w1318dp-h824dp-xhdpi")
    fun page_on_a_tablet() {
        page()
        save("page-tablet", black = true)
    }

    @Test
    @Config(qualifiers = "w1318dp-h824dp-xhdpi")
    fun sheet_on_a_tablet() {
        sheets()
        tap("holiday-photos.zip")
        save("sheet-archive-tablet")
    }
}
