package app.tether.phone

import androidx.activity.ComponentActivity
import androidx.activity.ComponentDialog
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import app.tether.phone.link.Answers
import app.tether.phone.link.Command
import app.tether.phone.link.PcState
import app.tether.phone.screen.PcScreen
import app.tether.phone.screen.PhoneShape
import app.tether.phone.screen.Quality
import app.tether.phone.screen.ScreenInfo
import app.tether.phone.screen.ScreenOpened
import app.tether.phone.screen.ScreenPort
import app.tether.phone.screen.ScreenPrefs
import app.tether.phone.screen.ScreenSession
import app.tether.phone.screen.ShapeNow
import app.tether.phone.ui.screen.ScreenPreview
import app.tether.phone.ui.screen.ScreenTools
import app.tether.phone.ui.screen.WhyFit
import app.tether.phone.ui.screen.whyFit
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
import java.util.concurrent.LinkedBlockingQueue

private fun info(shape: String?, width: Int = 1280, height: Int = 720, left: Int? = null): String {
    val told = shape?.let { ""","shape":"$it"""" }.orEmpty() + left?.let { ""","trial_left":$it""" }.orEmpty()
    val screens = """[{"id":0,"name":"Screen 1","primary":true,"x":0,"y":0,"width":2560,"height":1440}]"""
    return """{"screens":$screens,"screen":0,"width":$width,"height":$height$told}"""
}

/** A PC that answers a wish for the phone's shape with [says]. */
private class ShapePort(@Volatile var says: String?, private val left: Int? = null) : ScreenPort {
    val asked = CopyOnWriteArrayList<String>()

    /** The viewings that the PC was told are over, counted from one. */
    val ended = CopyOnWriteArrayList<Long>()
    /** Of each viewing its own: one may end after the next has begun. */
    private val packets = CopyOnWriteArrayList<LinkedBlockingQueue<ByteArray>>()

    @Synchronized
    override fun open(ask: String): ScreenOpened {
        packets += LinkedBlockingQueue(listOf(byteArrayOf(3, 0)))
        asked += ask
        val shape = "shape" in ask
        return ScreenOpened.Ok(asked.size.toLong(), ScreenInfo.parse(info(says.takeIf { shape }, left = left.takeIf { shape }))!!)
    }
    override fun next(handle: Long): ByteArray = packets[handle.toInt() - 1].take()
    override fun wantKey(handle: Long) = Unit
    override fun cut(handle: Long) {
        ended += handle
        packets[handle.toInt() - 1] += ByteArray(0)
    }

    fun ends() { packets.last() += ByteArray(0) }

    /** The screen changed, and this is what is so now. */
    fun tells(shape: String?) { packets.last() += byteArrayOf(6) + info(shape).encodeToByteArray() }
}

private const val SHAPE = """"shape":{"width":1830,"height":824}"""

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class MatchPhoneTest {
    @get:Rule val compose = createComposeRule()

    private val prefs = ScreenPrefs(RuntimeEnvironment.getApplication())
    private val run = CopyOnWriteArrayList<Command>()
    private var can by mutableStateOf<Boolean?>(true)
    private var shown by mutableStateOf<Int?>(null)

    private fun preview(port: ScreenPort) {
        val tools = ScreenTools(prefs, { false }) { decoder, ask ->
            ScreenSession(port, decoder, ask, CoroutineScope(Dispatchers.IO), Dispatchers.IO)
        }
        compose.setContent {
            TetherTheme(dark = true) { ScreenPreview(tools, true, run = { run += it }, chosen = shown, matchShape = can) }
        }
        until { compose.onAllNodesWithContentDescription("Full screen").fetchSemanticsNodes().isNotEmpty() }
    }

    private fun until(is_so: () -> Boolean) = compose.waitUntil(10_000, is_so)
    private fun there(text: String) = compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()
    private fun full() = compose.onNodeWithContentDescription("Full screen").performClick()
    private fun options() = compose.onNodeWithContentDescription("Options").performClick()
    private fun choice(text: String) = compose.onNodeWithText(text).performScrollTo()

    @Test
    fun the_words_between_phone_and_pc() {
        assertEquals("""{"screen":1,"height":720,"fps":30}""", Quality.WIFI.ask(1))
        assertEquals(
            """{"screen":null,"height":720,"fps":30,"shape":{"width":3088,"height":1440}}""",
            Quality.WIFI.ask(null, PhoneShape(3088, 1440)),
        )
        for (each in ShapeNow.entries) {
            assertEquals(each, ScreenInfo.parse(info(each.name.lowercase()))!!.shape)
        }
        assertEquals(9, ScreenInfo.parse(info("trial", left = 9))!!.trialLeft)
        assertNull(ScreenInfo.parse(info("trial"))!!.trialLeft)
        // An older PC, and one that has learned a new word.
        assertNull(ScreenInfo.parse(info(null))!!.shape)
        assertNull(ScreenInfo.parse(info("tilted"))!!.shape)
        assertEquals("""{"do":"keep_shape","keep":true}""", Command.KeepShape(true).json())
        assertNull(PcState().matchShape)
        for (said in listOf(null, false, true)) {
            assertEquals(said, Answers.storedState(PcState(matchShape = said).toJson())!!.matchShape)
        }
    }

    @Test
    fun what_the_pc_says_and_what_it_means() {
        assertNull(whyFit(null, ShapeNow.Matched))
        assertNull(whyFit(null, ShapeNow.Trial))
        assertNull(whyFit(ShapeNow.Trial, ShapeNow.Matched))
        assertEquals(WhyFit.Busy, whyFit(null, ShapeNow.Busy))
        assertEquals(WhyFit.Borrowed, whyFit(null, ShapeNow.Borrowed))
        assertEquals("a game began meanwhile", WhyFit.Busy, whyFit(ShapeNow.Matched, ShapeNow.Busy))
        assertEquals(WhyFit.Failed, whyFit(null, ShapeNow.Failed))
        assertEquals("it did not even say", WhyFit.Failed, whyFit(null, null))
        assertEquals(WhyFit.NotKept, whyFit(ShapeNow.Trial, null))
        assertEquals(WhyFit.Changed, whyFit(ShapeNow.Matched, null))
    }

    @Test
    fun who_had_fill_gets_fit() {
        val app = RuntimeEnvironment.getApplication()
        app.getSharedPreferences("screen", 0).edit().putBoolean("fill", true).apply()
        assertFalse(ScreenPrefs(app).match)
        ScreenPrefs(app).match = true
        assertTrue(ScreenPrefs(app).match)
    }

    @Test
    fun the_shape_is_asked_for_only_in_full_screen_and_only_with_match_phone() {
        val port = ShapePort("matched")
        preview(port)
        full()
        options()
        choice("Fit").assertIsSelected()
        assertEquals("Fit asks for nothing, so the picture need not start again", 1, port.asked.size)
        choice("Match phone").performClick()
        until { port.asked.size == 2 }
        assertTrue(port.asked[1], SHAPE in port.asked[1])
        choice("Match phone").assertIsSelected()
        assertTrue(prefs.match)
        // The same again is no change.
        choice("Match phone").performClick()
        compose.waitForIdle()
        assertEquals(2, port.asked.size)
        choice("Fit").performClick()
        until { port.asked.size == 3 }
        assertFalse("shape" in port.asked[2])
        assertFalse(prefs.match)
    }

    @Test
    fun it_is_kept_and_asked_for_at_once_the_next_time_and_ends_with_the_full_screen() {
        prefs.match = true
        val port = ShapePort("matched")
        preview(port)
        assertFalse("not for the small picture", "shape" in port.asked.single())
        full()
        until { port.asked.size == 2 }
        assertTrue(SHAPE in port.asked[1])
        options()
        choice("Exit full screen").performClick()
        until { port.asked.size == 3 }
        assertFalse("shape" in port.asked[2])
    }

    @Test
    fun the_first_time_it_is_on_trial_and_kept() {
        prefs.match = true
        val port = ShapePort("trial")
        preview(port)
        full()
        until { there("Does the monitor look right?") }
        for (each in listOf("Keep", "Back")) {
            val box = compose.onNodeWithText(each).getUnclippedBoundsInRoot()
            assertTrue(each, box.bottom - box.top >= 48.dp)
        }
        compose.onNodeWithText("Keep").performClick()
        compose.waitForIdle()
        assertEquals(listOf<Command>(Command.KeepShape(true)), run)
        assertFalse(there("Does the monitor look right?"))
        options()
        choice("Match phone").assertIsSelected()
        assertEquals("the picture goes on", 2, port.asked.size)
    }

    @Test
    fun another_monitor_is_another_trial_and_no_picture_no_question() {
        prefs.match = true
        val port = ShapePort("trial")
        preview(port)
        full()
        until { there("Keep") }
        compose.onNodeWithText("Keep").performClick()
        compose.waitForIdle()
        // A viewing that begins anew, as it does for another of the PC's screens.
        shown = 1
        compose.waitForIdle()
        until { there("Does the monitor look right?") }
        port.ends()
        until { !there("Does the monitor look right?") }
    }

    @Test
    fun back_is_fit_also_the_next_time() {
        prefs.match = true
        val port = ShapePort("trial")
        preview(port)
        full()
        until { there("Back") }
        compose.onNodeWithText("Back").performClick()
        until { port.asked.size == 3 }
        assertEquals(listOf<Command>(Command.KeepShape(false)), run)
        assertFalse("shape" in port.asked[2])
        assertFalse(prefs.match)
        assertFalse(there("Does the monitor look right?"))
    }

    @Test
    fun unanswered_it_is_fit_and_said_why() {
        prefs.match = true
        val port = ShapePort("trial", left = 1)
        preview(port)
        full()
        until { there("Does the monitor look right?") }
        port.tells(null)
        until { there(WhyFit.NotKept.words) }
        assertFalse(there("Does the monitor look right?"))
        assertFalse("not on trial again by itself", prefs.match)
        options()
        choice("Fit").assertIsSelected()
        assertEquals("the picture goes on", 2, port.asked.size)
    }

    @Test
    fun the_trial_is_counted_from_what_the_pc_says_and_put_back_early_is_not_called_unkept() {
        prefs.match = true
        val port = ShapePort("trial", left = 9)
        preview(port)
        full()
        until { there("Does the monitor look right?") }
        assertTrue((7..9).any { there("It goes back by itself in $it s.") })
        port.tells(null)
        until { there(WhyFit.Changed.words) || there(WhyFit.NotKept.words) }
        assertTrue(there(WhyFit.Changed.words))
        assertTrue("the choice stays for the next time", prefs.match)
    }

    @Test
    fun a_game_leaves_it_at_fit_with_a_line_and_it_can_be_tried_again() {
        prefs.match = true
        val port = ShapePort("busy")
        preview(port)
        full()
        until { there(WhyFit.Busy.words) }
        options()
        choice("Fit").assertIsSelected()
        choice("Match phone").assertIsNotSelected()
        compose.onNodeWithText(WhyFit.Busy.words).assertExists()
        assertEquals(2, port.asked.size)
        assertTrue("the choice itself stays for the next time", prefs.match)
        port.says = "matched"
        choice("Match phone").performClick()
        until { port.asked.size == 3 }
        assertTrue(SHAPE in port.asked[2])
        compose.waitUntil(10_000) { !there(WhyFit.Busy.words) }
        choice("Match phone").assertIsSelected()
    }

    @Test
    fun put_back_at_the_pc_the_phone_does_not_change_it_again() {
        prefs.match = true
        val port = ShapePort("matched")
        preview(port)
        full()
        until { port.asked.size == 2 }
        options()
        choice("Match phone").assertIsSelected()
        port.tells(null)
        until { there(WhyFit.Changed.words) }
        choice("Fit").assertIsSelected()
        // Another quality starts the picture again, but not the shape.
        choice("Preview settings").performClick()
        compose.onNodeWithText("60").performScrollTo().performClick()
        until { port.asked.size == 3 }
        assertFalse(port.asked[2], "shape" in port.asked[2])
    }

    @Test
    fun one_that_was_kept_and_then_put_back_is_not_called_unkept() {
        prefs.match = true
        val port = ShapePort("trial")
        preview(port)
        full()
        until { there("Keep") }
        compose.onNodeWithText("Keep").performClick()
        compose.waitForIdle()
        port.tells(null)
        until { there(WhyFit.Changed.words) || there(WhyFit.NotKept.words) }
        assertTrue(there(WhyFit.Changed.words))
        assertTrue("the choice stays for the next time", prefs.match)
    }

    @Test
    fun a_pc_that_cannot_offers_nothing_and_one_that_may_not_says_where_to_turn_it_on() {
        prefs.match = true
        can = null
        val port = ShapePort(null)
        preview(port)
        full()
        options()
        assertFalse(there("Picture") || there("Fit") || there("Match phone"))
        assertEquals(1, port.asked.size)
        can = false
        compose.waitForIdle()
        choice("Fit").assertIsSelected()
        choice("Match phone").assertIsNotEnabled()
        compose.onNodeWithText("Turn on", substring = true).assertExists()
        assertEquals(1, port.asked.size)
        // Turned on at the PC.
        can = true
        compose.waitForIdle()
        until { port.asked.size == 2 }
        assertTrue(SHAPE in port.asked[1])
    }
}

/**
 * The owner's rule: when the preview is closed, the PC's display settings are as before. The
 * PC sees to that as soon as the viewing with the shape is over (tether-control tests/shape.rs),
 * so here it has to be over, whichever way it was closed.
 */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class MatchPhoneClosedTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private var can by mutableStateOf<Boolean?>(true)
    private var shown by mutableStateOf<Int?>(null)
    private var open by mutableStateOf(true)
    private var round by mutableIntStateOf(0)

    private fun until(what: String, isSo: () -> Boolean) = compose.waitUntil(what, 10_000, isSo)
    private fun click(text: String) = compose.onNodeWithText(text).performScrollTo().performClick()
    private fun state(to: Lifecycle.State) = compose.activityRule.scenario.moveToState(to)

    @Test
    fun however_it_is_closed_the_viewing_with_the_shape_is_over() {
        val prefs = ScreenPrefs(RuntimeEnvironment.getApplication())
        val port = ShapePort("matched")
        val tools = ScreenTools(prefs, { false }) { decoder, ask ->
            ScreenSession(port, decoder, ask, CoroutineScope(Dispatchers.IO), Dispatchers.IO)
        }
        compose.setContent {
            TetherTheme(dark = true) {
                key(round) { if (open) ScreenPreview(tools, true, run = {}, chosen = shown, matchShape = can) }
            }
        }
        fun options() { compose.onNodeWithContentDescription("Options").performClick() }
        // Whether the shape is asked for again after it.
        val ways = listOf<Triple<String, Boolean, () -> Unit>>(
            Triple("the back gesture", false) {
                // The full screen is a dialog, with a back gesture of its own.
                val dialog = ShadowDialog.getLatestDialog() as ComponentDialog
                compose.runOnUiThread { dialog.onBackPressedDispatcher.onBackPressed() }
            },
            Triple("Exit full screen", false) { options(); click("Exit full screen") },
            Triple("Fit", false) { options(); click("Fit") },
            Triple("another screen", true) { shown = 1 },
            // The app is swiped away, the phone is locked, or a call comes.
            Triple("not in front any more", false) { state(Lifecycle.State.CREATED) },
            Triple("the page is left", false) { open = false },
            Triple("turned off at the PC", false) { can = false },
        )
        for ((way, again, close) in ways) {
            prefs.match = true
            shown = null
            can = true
            open = true
            round++
            until("$way: the small preview") {
                compose.onAllNodesWithContentDescription("Full screen").fetchSemanticsNodes().isNotEmpty()
            }
            compose.onNodeWithContentDescription("Full screen").performClick()
            until("$way: the full screen") { "shape" in port.asked.last() }
            val viewing = port.asked.size
            close()
            until("$way: over") { viewing.toLong() in port.ended }
            compose.waitForIdle()
            assertEquals(way, again, port.asked.drop(viewing).any { "shape" in it })
            if (way == "not in front any more") state(Lifecycle.State.RESUMED)
        }
    }
}
