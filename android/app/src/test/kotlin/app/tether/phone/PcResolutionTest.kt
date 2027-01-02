package app.tether.phone

import androidx.activity.ComponentActivity
import androidx.activity.ComponentDialog
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.lifecycle.Lifecycle
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.LinkCode
import app.tether.phone.link.PcState
import app.tether.phone.link.ScreenScale
import app.tether.phone.screen.ListedSize
import app.tether.phone.screen.PcSize
import app.tether.phone.screen.PcSizes
import app.tether.phone.screen.PhoneShape
import app.tether.phone.screen.Quality
import app.tether.phone.screen.ScreenInfo
import app.tether.phone.screen.ScreenOpened
import app.tether.phone.screen.ScreenPort
import app.tether.phone.screen.ScreenPrefs
import app.tether.phone.screen.ScreenSession
import app.tether.phone.screen.ShapeNow
import app.tether.phone.ui.screen.PcSizeUi
import app.tether.phone.ui.screen.ScreenPreview
import app.tether.phone.ui.screen.ScreenTools
import app.tether.phone.ui.screen.WhyFit
import app.tether.phone.ui.screen.WhySize
import app.tether.phone.ui.screen.whySize
import app.tether.phone.ui.theme.TetherTheme
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowDialog
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.LinkedBlockingQueue

private fun said(size: PcSize, shape: String?, screen: Int = 0): String {
    val told = shape?.let { ""","shape":"$it"""" }.orEmpty()
    val screens = """[{"id":0,"name":"Screen 1","primary":true,"x":0,"y":0,"width":${size.width},"height":${size.height}},""" +
        """{"id":1,"name":"TV","primary":false,"x":9000,"y":0,"width":3840,"height":2160}]"""
    return """{"screens":$screens,"screen":$screen,"width":1280,"height":720$told}"""
}

private val OWN = PcSize(2560, 1440)
private val WISH = Regex(""""(shape|size)":\{"width":(\d+),"height":(\d+)\}""")

/** A PC whose screen takes what is asked for when [says] is "matched". */
private class SizePort : ScreenPort {
    @Volatile var says: String? = "matched"
    @Volatile var toShape: String? = "matched"

    /** While it is closed, the PC has not answered yet. */
    @Volatile var gate = CountDownLatch(0)
    val asked = CopyOnWriteArrayList<String>()
    val ended = CopyOnWriteArrayList<Long>()
    private val packets = LinkedBlockingQueue<ByteArray>()

    override fun open(ask: String): ScreenOpened {
        asked += ask
        packets.clear()
        packets += byteArrayOf(3, 0)
        gate.await()
        val wish = WISH.find(ask)?.groupValues
        val answer = if (wish == null) null else if (wish[1] == "size") says else toShape
        val now = if (answer == "matched") PcSize(wish!![2].toInt(), wish[3].toInt()) else OWN
        val screen = if (""""screen":1""" in ask) 1 else 0
        return ScreenOpened.Ok(asked.size.toLong(), ScreenInfo.parse(said(now, answer, screen))!!)
    }
    override fun next(handle: Long): ByteArray = packets.take()
    override fun wantKey(handle: Long) = Unit
    override fun cut(handle: Long) {
        ended += handle
        packets += ByteArray(0)
    }
    fun stops() { packets += byteArrayOf(5, 's'.code.toByte()) }
    fun tells(shape: String?) { packets += byteArrayOf(6) + said(OWN, shape).encodeToByteArray() }
}

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class PcResolutionTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val prefs = ScreenPrefs(RuntimeEnvironment.getApplication())
    private val port = SizePort()
    private var can by mutableStateOf<Boolean?>(true)
    private var shown by mutableStateOf<Int?>(null)
    private var open by mutableStateOf(true)
    private var round by mutableIntStateOf(0)
    private var allowed by mutableStateOf(true)
    private var inline by mutableStateOf(true)
    private var scales by mutableStateOf(emptyList<ScreenScale>())
    @Volatile private var metered = false

    /** The screens whose sizes were asked for. */
    private val listed = CopyOnWriteArrayList<Int?>()
    private var sizes = PcSizes(
        listOf(
            ListedSize(OWN, saved = true, own = true),
            ListedSize(PcSize(1920, 1200)),
            ListedSize(PcSize(1920, 1080)),
            ListedSize(PcSize(1280, 720)),
        ),
    )

    private fun preview() {
        val tools = ScreenTools(prefs, { metered }, sizes = {
            listed += it
            sizes
        }) { decoder, ask -> ScreenSession(port, decoder, ask, CoroutineScope(Dispatchers.IO), Dispatchers.IO) }
        compose.setContent {
            TetherTheme(dark = true) {
                key(round) {
                    if (open) {
                        ScreenPreview(
                            tools, allowed, inline = inline, scales = scales, chosen = shown, choose = { shown = it },
                            matchShape = can, canSize = can,
                        )
                    }
                }
            }
        }
        until { compose.onAllNodesWithContentDescription("Full screen").fetchSemanticsNodes().isNotEmpty() }
    }

    private fun until(isSo: () -> Boolean) = compose.waitUntil(10_000, isSo)
    private fun there(text: String) = compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()
    private fun click(text: String) = compose.onNodeWithText(text).performScrollTo().performClick()
    private fun settings() = compose.onNodeWithContentDescription("Preview settings", substring = true).performClick()
    private fun choice(text: String) = compose.onNode(hasText(text) and isSelectable()).performScrollTo()

    /** Opens the settings and the row, and picks [size]. */
    private fun pick(size: String) {
        settings()
        until { there(OWN.words) }
        click(OWN.words)
        until { there(size) }
        choice(size).performClick()
    }

    private fun back() {
        val sheet = ShadowDialog.getLatestDialog() as ComponentDialog
        compose.runOnUiThread { sheet.onBackPressedDispatcher.onBackPressed() }
        until { !there("Frames a second") }
        compose.waitForIdle()
    }

    @Test
    fun the_words_between_phone_and_pc() {
        assertEquals(
            """{"screen":1,"height":720,"fps":30,"size":{"width":1920,"height":1080}}""",
            Quality.WIFI.ask(1, size = PcSize(1920, 1080)),
        )
        assertFalse("the shape comes first", "size" in Quality.WIFI.ask(1, PhoneShape(3088, 1440), PcSize(1920, 1080)))
        assertNull(PcState().pcSize)
        for (each in listOf(null, false, true)) {
            assertEquals(each, Answers.storedState(PcState(pcSize = each).toJson())!!.pcSize)
        }
    }

    @Test
    fun the_list_from_the_pc() {
        val text = """{"ok":{"sizes":[{"width":2560,"height":1440,"rate":240,"saved":true,"own":true},""" +
            """{"width":0,"height":5},{"height":5},7,{"width":1920,"height":1080,"rate":240,"saved":false,"own":false}]}}"""
        assertEquals(
            Answer.Ok(PcSizes(listOf(ListedSize(OWN, saved = true, own = true), ListedSize(PcSize(1920, 1080))))),
            Answers.screenSizes(text),
        )
        for (why in ShapeNow.entries) {
            assertEquals(Answer.Ok(PcSizes(why = why)), Answers.screenSizes("""{"ok":{"sizes":[],"why":"${why.wire}"}}"""))
        }
        assertEquals(Answer.Ok(PcSizes(why = ShapeNow.Failed)), Answers.screenSizes("""{"ok":{"sizes":[],"why":"tilted"}}"""))
        assertEquals(Answer.Error(LinkCode.Failed), Answers.screenSizes("""{"error":"failed"}"""))
        val many = (1..99).joinToString(",") { """{"width":${2000 + it},"height":1000}""" }
        assertEquals(PcSizes.MOST, (Answers.screenSizes("""{"ok":{"sizes":[$many]}}""") as Answer.Ok).value.list.size)
    }

    @Test
    fun the_proportions_of_the_monitor() {
        for ((w, h) in listOf(1920 to 1080, 1366 to 768, 1360 to 768, 1280 to 720)) assertTrue("$w", PcSize(w, h).isLike(OWN))
        for ((w, h) in listOf(1920 to 1200, 1024 to 768, 3440 to 1440)) assertFalse("$w", PcSize(w, h).isLike(OWN))
    }

    @Test
    fun what_the_pc_says_and_what_it_means() {
        assertNull(whySize(null, ShapeNow.Matched))
        assertEquals(WhySize.Busy, whySize(ShapeNow.Matched, ShapeNow.Busy))
        assertEquals(WhySize.Borrowed, whySize(null, ShapeNow.Borrowed))
        assertEquals(WhySize.Failed, whySize(null, ShapeNow.Failed))
        assertEquals("it did not even say", WhySize.Failed, whySize(null, null))
        assertEquals(WhySize.Duplicated, whySize(null, ShapeNow.Duplicated))
        assertEquals(WhySize.Turned, whySize(null, ShapeNow.Turned))
        assertEquals(WhySize.Waiting, whySize(null, ShapeNow.Waiting))
        assertEquals("Another device has just chosen a size.", whySize(null, ShapeNow.Overtaken)?.words)
        assertEquals(WhySize.Changed, whySize(ShapeNow.Matched, null))
    }

    @Test
    fun the_list_is_read_only_when_the_settings_open() {
        preview()
        compose.waitForIdle()
        assertTrue(listed.isEmpty())
        settings()
        until { listed.size == 1 }
        until { there(OWN.words) }
        assertFalse("closed, it is one row", there("1920 x 1080"))
        assertTrue(there("Your PC goes back to its own size when the preview closes."))
        click(OWN.words)
        until { there("1920 x 1080") }
        choice("As in Windows, 2560 x 1440").assertIsSelected()
        assertTrue(there("1280 x 720"))
        assertFalse("of other proportions", there("1920 x 1200"))
        click("Other sizes")
        until { there("1920 x 1200") }
        assertEquals(listOf<Int?>(0), listed.toList())
        assertEquals("looking changes nothing", 1, port.asked.size)
    }

    @Test
    fun a_size_is_asked_for_and_as_in_windows_ends_it() {
        preview()
        pick("1920 x 1080")
        until { port.asked.size == 2 }
        assertTrue(port.asked[1], """"size":{"width":1920,"height":1080}""" in port.asked[1])
        until { 1L in port.ended }
        // The row says what is so now, and the choice is marked.
        until { compose.onAllNodesWithText("1920 x 1080").fetchSemanticsNodes().size == 2 }
        choice("1920 x 1080").assertIsSelected()
        choice("1920 x 1080").performClick()
        compose.waitForIdle()
        assertEquals("the same again is no change", 2, port.asked.size)
        choice("As in Windows, 2560 x 1440").performClick()
        until { port.asked.size == 3 }
        assertFalse("size" in port.asked[2])
        until { there(OWN.words) }
    }

    @Test
    fun while_the_pc_changes_the_list_stays_and_is_not_read_again() {
        preview()
        port.gate = CountDownLatch(1)
        pick("1920 x 1080")
        until { port.asked.size == 2 }
        compose.waitForIdle()
        val there = there("1280 x 720")
        port.gate.countDown()
        assertTrue(there)
        until { compose.onAllNodesWithText("1920 x 1080").fetchSemanticsNodes().size == 2 }
        assertEquals(1, listed.size)
    }

    @Test
    fun it_goes_along_into_full_screen_and_back_and_with_another_quality() {
        preview()
        pick("1280 x 720")
        until { port.asked.size == 2 }
        click("60")
        until { port.asked.size == 3 }
        assertTrue("size" in port.asked[2])
        back()
        compose.onNodeWithContentDescription("Full screen").performClick()
        compose.onNodeWithContentDescription("Options").performClick()
        click("Exit full screen")
        until { !there("Exit full screen") }
        assertEquals("the picture goes on", 3, port.asked.size)
    }

    @Test
    fun match_phone_has_the_say_in_full_screen_and_fit_brings_the_size_back() {
        preview()
        pick("1920 x 1080")
        until { port.asked.size == 2 }
        back()
        compose.onNodeWithContentDescription("Full screen").performClick()
        compose.onNodeWithContentDescription("Options").performClick()
        click("Match phone")
        until { port.asked.size == 3 }
        assertTrue(port.asked[2], "shape" in port.asked[2] && "size" !in port.asked[2])
        listed.clear()
        click("Preview settings")
        until { there("Match phone sets it") }
        compose.onNodeWithText("Match phone sets it").assertIsNotEnabled()
        assertFalse(there("Your PC goes back to its own size when the preview closes."))
        assertTrue("nothing to choose, nothing to ask", listed.isEmpty())
        back()
        compose.onNodeWithContentDescription("Options").performClick()
        click("Fit")
        until { port.asked.size == 4 }
        assertTrue(port.asked[3], """"size":{"width":1920,"height":1080}""" in port.asked[3])
    }

    @Test
    fun when_match_phone_fails_the_size_is_back_but_not_when_someone_put_the_screen_back() {
        prefs.match = true
        port.toShape = "failed"
        preview()
        pick("1920 x 1080")
        until { port.asked.size == 2 }
        back()
        compose.onNodeWithContentDescription("Full screen").performClick()
        until { port.asked.size == 4 }
        assertTrue("shape" in port.asked[2])
        assertTrue("size" in port.asked[3])
        until { there(WhyFit.Failed.words) }
        port.toShape = "matched"
        compose.onNodeWithContentDescription("Options").performClick()
        click("Match phone")
        until { port.asked.size == 5 }
        assertTrue("shape" in port.asked[4])
        until { !there(WhyFit.Failed.words) }
        port.tells(null)
        until { there(WhyFit.Changed.words) }
        compose.waitForIdle()
        assertEquals("the phone does not change it again", 5, port.asked.size)
    }

    @Test
    fun refused_it_says_why_and_can_be_tried_again() {
        for ((word, why) in listOf("busy" to WhySize.Busy, "borrowed" to WhySize.Borrowed, "failed" to WhySize.Failed)) {
            port.says = word
            port.asked.clear()
            round++
            compose.waitForIdle()
            if (round == 1) preview() else until { port.asked.size == 1 }
            pick("1920 x 1080")
            until { there(why.words) }
            choice("As in Windows, 2560 x 1440").assertIsSelected()
            // Another quality starts the picture again, but not the size.
            click(if (round % 2 == 0) "30" else "60")
            until { port.asked.size == 3 }
            assertFalse(port.asked[2], "size" in port.asked[2])
            port.says = "matched"
            choice("1920 x 1080").performClick()
            until { port.asked.size == 4 }
            assertTrue("size" in port.asked[3])
            until { !there(why.words) }
            back()
        }
    }

    @Test
    fun put_back_at_the_pc_it_is_said_and_not_asked_again() {
        preview()
        pick("1920 x 1080")
        until { port.asked.size == 2 }
        back()
        compose.onNodeWithContentDescription("Full screen").performClick()
        port.tells(null)
        until { there(WhySize.Changed.words) }
        compose.waitForIdle()
        assertEquals(2, port.asked.size)
    }

    @Test
    fun a_screen_that_has_no_sizes_says_why() {
        sizes = PcSizes(why = ShapeNow.Duplicated)
        preview()
        settings()
        until { there(OWN.words) }
        click(OWN.words)
        until { there(WhySize.Duplicated.words) }
        choice("As in Windows").assertIsSelected()
    }

    @Test
    fun a_pc_that_cannot_has_no_row_and_one_that_may_not_says_where_to_turn_it_on() {
        can = null
        preview()
        settings()
        until { there("Frames a second") }
        assertFalse(there("PC resolution"))
        can = false
        until { there("PC resolution") }
        compose.onNodeWithText(OWN.words).assertIsNotEnabled()
        assertTrue(there("Turn on “Let phones and tablets change the screen's size while they watch” in Tether on the PC first."))
        compose.waitForIdle()
        assertTrue(listed.isEmpty())
        assertEquals(1, port.asked.size)
    }

    /** The owner's rule, as in MatchPhoneClosedTest: however it is closed, the viewing with the size is over. */
    @Test
    fun however_it_is_closed_the_size_is_over_and_the_next_opening_is_as_in_windows() {
        preview()
        val ways = listOf<Pair<String, () -> Unit>>(
            "another screen" to { shown = 1 },
            "not in front any more" to { compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED) },
            "the page is left" to { open = false },
            "turned off at the PC" to { can = false },
        )
        for ((way, close) in ways) {
            pick("1920 x 1080")
            until { "size" in port.asked.last() }
            back()
            val viewing = port.asked.size
            close()
            compose.waitForIdle()
            until { viewing.toLong() in port.ended }
            compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
            can = true
            open = true
            shown = null
            round++
            compose.waitForIdle()
            until { port.asked.size > viewing }
            until { compose.onAllNodesWithContentDescription("Full screen").fetchSemanticsNodes().isNotEmpty() }
            compose.waitForIdle()
            assertFalse(way, port.asked.drop(viewing).any { "size" in it })
        }
    }

    /** Without a picture for [millis], and what is asked for once it is there again. */
    private fun without(millis: Long, end: () -> Unit, again: () -> Unit): String {
        val viewing = port.asked.size
        // Else time goes on until nothing is waited for any more.
        compose.mainClock.autoAdvance = false
        end()
        compose.waitForIdle()
        compose.mainClock.advanceTimeBy(millis)
        again()
        compose.waitForIdle()
        compose.mainClock.advanceTimeBy(100)
        compose.mainClock.autoAdvance = true
        until { port.asked.size > viewing }
        compose.waitForIdle()
        return port.asked.last()
    }

    /** M4, and M3 for a PC that is out of reach or was restarted. */
    @Test
    fun without_a_picture_the_size_lasts_for_a_turn_of_the_phone_and_not_longer() {
        preview()
        val ways = listOf<Triple<String, () -> Unit, () -> Unit>>(
            Triple("on its side, or the touchpad is set up", { inline = false }, { inline = true }),
            Triple("the switch at the PC, or no PC", { allowed = false }, { allowed = true }),
        )
        for ((way, end, again) in ways) {
            pick("1920 x 1080")
            until { "size" in port.asked.last() }
            back()
            assertTrue(way, "size" in without(1_000, end, again))
            assertFalse(way, "size" in without(3_000, end, again))
        }
    }

    @Test
    fun a_tap_on_mobile_data_does_not_bring_an_old_size_back() {
        preview()
        pick("1920 x 1080")
        until { "size" in port.asked.last() }
        back()
        val asked = without(3_000, {
            metered = true
            inline = false
            compose.waitForIdle()
            compose.mainClock.advanceTimeBy(100)
            inline = true
        }) { compose.onNodeWithText("Tap to show the screen. It uses mobile data.").performClick() }
        assertFalse(asked, "size" in asked)
    }

    /** M3: "Stop" on the PC's bar turns the switch off; however soon it is on again. */
    @Test
    fun stopped_at_the_pc_the_size_is_not_set_again_by_itself() {
        preview()
        pick("1920 x 1080")
        until { "size" in port.asked.last() }
        back()
        val viewing = port.asked.size
        port.stops()
        until { viewing.toLong() in port.ended }
        compose.waitForIdle()
        assertFalse("size" in without(100, { allowed = false }, { allowed = true }))
    }

    /** M7. */
    @Test
    fun a_list_that_did_not_come_can_be_asked_for_again() {
        val all = sizes
        sizes = PcSizes(why = ShapeNow.Failed)
        preview()
        settings()
        until { there(OWN.words) }
        click(OWN.words)
        until { there("The PC did not say which sizes it has.") }
        compose.waitForIdle()
        assertEquals("not by itself", 1, listed.size)
        sizes = all
        click("Try again")
        until { there("1920 x 1080") }
        assertEquals(2, listed.size)
        assertFalse(there("Try again"))
    }

    /** I2: the display scale is the row below, and one chosen now goes with the size. */
    @Test
    fun a_scale_chosen_with_a_size_is_said_to_go_back() {
        scales = listOf(ScreenScale(0, 0, 125, 125, listOf(100, 125, 150)))
        val goes = "It goes back when the preview closes."
        fun said() = compose.onAllNodesWithText(goes, substring = true).fetchSemanticsNodes().isNotEmpty()
        preview()
        pick("1920 x 1080")
        until { said() }
        choice("As in Windows, 2560 x 1440").performClick()
        until { !said() }
    }

    /** N15: Match phone ends before the preview does. */
    @Test
    fun a_scale_chosen_with_match_phone_goes_back_with_full_screen() {
        val chosen = PcSizeUi(can = true, chosen = PcSize(1920, 1080))
        assertEquals("It goes back when the preview closes.", chosen.goesBack)
        assertEquals("It goes back when you leave full screen.", chosen.copy(matched = true).goesBack)
        assertNull(chosen.copy(why = WhySize.Busy).goesBack)
        assertNull(PcSizeUi(can = true).goesBack)
    }

    @Test
    fun the_same_screen_again_after_the_app_was_away_is_as_in_windows() {
        preview()
        pick("1920 x 1080")
        until { "size" in port.asked.last() }
        back()
        val viewing = port.asked.size
        compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        until { viewing.toLong() in port.ended }
        compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        until { port.asked.size > viewing }
        compose.waitForIdle()
        assertEquals("begun once", viewing + 1, port.asked.size)
        assertFalse(port.asked.last(), "size" in port.asked.last())
    }
}
