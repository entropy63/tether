package app.tether.phone

import androidx.activity.ComponentActivity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.click
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import androidx.compose.ui.unit.width
import androidx.lifecycle.Lifecycle
import app.tether.phone.apps.AppIcon
import app.tether.phone.apps.AppShelf
import app.tether.phone.apps.AppsFeed
import app.tether.phone.apps.AppsPort
import app.tether.phone.apps.AppsUi
import app.tether.phone.apps.Said
import app.tether.phone.apps.Saying
import app.tether.phone.data.PcStore
import app.tether.phone.link.Answer
import app.tether.phone.link.Command
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcApp
import app.tether.phone.link.PcApps
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.ui.apps.AppsActions
import app.tether.phone.ui.apps.AppsScreen
import app.tether.phone.ui.apps.AppsTab
import app.tether.phone.ui.apps.Cell
import app.tether.phone.ui.apps.Reach
import app.tether.phone.ui.apps.cells
import app.tether.phone.ui.apps.found
import app.tether.phone.ui.apps.soonSeen
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.theme.TetherTheme
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Made-up apps, in the order the PC sends them. */
internal val SampleApps = listOf(
    "Browser", "Calculator", "Calendar", "Camera", "Files", "Games", "Mail", "Music", "Notes", "Paint", "PC settings",
    "Photos", "Remote desktop", "Screen recorder and editor", "Terminal", "Videos", "Voice recorder", "Weather",
).mapIndexed { i, name -> PcApp("%016x".format(i + 1), name, 1) }

internal fun sample(name: String) = SampleApps.first { it.name == name }

/** The page's rules. */
class AppsLogicTest {
    private fun named(vararg names: String) = names.mapIndexed { i, name -> PcApp("%016x".format(i), name, 0) }
    private fun names(apps: List<PcApp>) = apps.map { it.name }

    @Test
    fun a_word_is_found_anywhere_in_the_name_without_regard_to_capitals_or_accents() {
        assertEquals(
            listOf("Remote desktop", "Screen recorder and editor", "Voice recorder"), names(found(SampleApps, "re")),
        )
        assertEquals(listOf("Voice recorder"), names(found(SampleApps, " recorder  VOI ")))
        val apps = named("Café Éditeur", "ÉDITEUR", "Uber", "أخبار")
        assertEquals(listOf("Café Éditeur", "ÉDITEUR"), names(found(apps, "editeur")))
        assertEquals(listOf("Café Éditeur"), names(found(apps, "CAFÉ")))
        assertEquals(listOf("Uber"), names(found(apps, "üb")))
        assertEquals(listOf("أخبار"), names(found(apps, "اخبار")))
        assertEquals(emptyList<String>(), names(found(apps, "zz")))
    }

    private fun shown(cells: List<Cell>) = cells.map {
        when (it) {
            is Cell.Heading -> "# ${it.text}"
            is Cell.App -> it.app.name
        }
    }

    @Test
    fun pinned_apps_come_first_in_their_order_and_one_that_is_gone_is_not_shown() {
        val apps = named("A", "B", "C")
        assertEquals(listOf("# All apps", "A", "B", "C"), shown(cells(apps, emptyList(), "")))
        val pins = listOf(apps[2].id, "00000000000000ff", apps[0].id)
        assertEquals(listOf("# Pinned", "C", "A", "# All apps", "A", "B", "C"), shown(cells(apps, pins, " ")))
        assertEquals(listOf("# All apps", "B"), shown(cells(apps.subList(1, 2), pins, "")))
        assertEquals(listOf("# 1 app", "C"), shown(cells(apps, pins, "c")))
        assertEquals(listOf("# No app with that name"), shown(cells(apps, pins, "x")))
        assertEquals(emptyList<String>(), shown(cells(emptyList(), pins, "")))
        // The same app twice needs two names in the grid.
        assertEquals(7, cells(apps, pins, "").map { it.key }.toSet().size)
    }

    @Test
    fun icons_are_wanted_for_the_screen_first_then_what_is_near() {
        val apps = named(*Array(100) { "App $it" })
        val cells = cells(apps, emptyList(), "")
        val soon = soonSeen(cells, 31, 42).map { id -> apps.indexOfFirst { it.id == id } }
        assertEquals((30..41) + (42..53) + (26..29), soon)
        assertEquals((0..22).toList(), soonSeen(cells, 0, 11).map { id -> apps.indexOfFirst { it.id == id } })
    }
}

/** "Open an app" and the row on Home that opens it. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class AppsScreenTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()
    @get:Rule val folder = TemporaryFolder()

    private var ui by mutableStateOf(AppsUi(SampleApps, looked = true))
    private var reach by mutableStateOf(Reach.Online)
    private var text by mutableStateOf(1f)
    private val opened = mutableListOf<String>()
    private var left = 0
    private val pinned = mutableListOf<Pair<String, Boolean>>()
    private var wanted = emptyList<String>()

    private fun show() {
        val actions = AppsActions(
            back = { left++ },
            open = { opened += it.name },
            pin = { app, on -> pinned += app.name to on },
            want = { wanted = it },
        )
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, text)) {
                TetherTheme(dark = true) { AppsScreen(ui, "My-PC", reach, actions) }
            }
        }
        compose.waitForIdle()
    }

    private fun tile(name: String) = compose.onAllNodesWithContentDescription("$name, opens on My-PC").onFirst()
    private fun back() {
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
    }

    private fun many(n: Int, stamp: Long = 0) = (1..n).map { PcApp("%016x".format(it * 10), "App $it", stamp) }

    @Test
    fun a_tap_opens_and_holding_offers_to_pin() {
        show()
        compose.onNodeWithText("Pinned").assertDoesNotExist()
        tile("Music").performClick()
        assertEquals(listOf("Music"), opened)

        tile("Photos").performTouchInput { longClick() }
        compose.onNodeWithText("Pinned apps come first in this window.").assertExists()
        compose.onNodeWithText("Open on My-PC").performClick()
        compose.waitForIdle()
        assertEquals(listOf("Music", "Photos"), opened)
        compose.onNodeWithText("Pin to the top").assertDoesNotExist()

        tile("Photos").performTouchInput { longClick() }
        compose.onNodeWithText("Pin to the top").performClick()
        assertEquals(listOf("Photos" to true), pinned)
        ui = ui.copy(pins = listOf(sample("Photos").id))
        compose.onNodeWithText("Pinned").assertExists()
        tile("Photos").performTouchInput { longClick() }
        compose.onNodeWithText("Unpin").performClick()
        assertEquals("Photos" to false, pinned.last())
        assertEquals(2, opened.size)
    }

    @Test
    fun the_cross_and_back_empty_the_search_before_the_page_closes() {
        show()
        compose.onNodeWithTag("search").performTextInput("RE")
        compose.onNodeWithText("3 apps").assertExists()
        compose.onNodeWithText("All apps").assertDoesNotExist()
        compose.onNodeWithContentDescription("Clear").performClick()
        compose.onNodeWithText("All apps").assertExists()
        compose.onNodeWithContentDescription("Clear").assertDoesNotExist()

        compose.onNodeWithTag("search").performTextInput("zzz")
        compose.onNodeWithText("No app with that name").assertExists()
        back()
        compose.onNodeWithText("All apps").assertExists()
        assertTrue(!compose.activity.isFinishing)
    }

    @Test
    fun out_of_reach_the_last_list_is_there_and_does_nothing() {
        reach = Reach.Away
        show()
        tile("Music").assertIsNotEnabled()
        compose.onNodeWithText("Can't reach My-PC. These are its apps from last time.").assertExists()
        // Coming back to the app is a moment of connecting, not worth a word.
        reach = Reach.Connecting
        compose.mainClock.advanceTimeBy(500)
        compose.onNodeWithTag("message").assertDoesNotExist()
        compose.mainClock.advanceTimeBy(1_000)
        compose.onNodeWithText("Connecting to My-PC…").assertExists()
        reach = Reach.Online
        tile("Music").assertIsEnabled()
        compose.onNodeWithTag("message").assertDoesNotExist()
    }

    @Test
    fun a_page_with_nothing_says_why() {
        ui = AppsUi()
        show()
        fun says(text: String, set: () -> Unit) {
            set()
            compose.waitForIdle()
            compose.onNodeWithText(text).assertExists()
        }
        // The phone looks at what it kept first: a list may be here in a moment.
        compose.onNodeWithText("Reading the apps of My-PC…").assertDoesNotExist()
        says("Reading the apps of My-PC…") { ui = AppsUi(looked = true) }
        says("My-PC did not answer. Trying again.") { ui = AppsUi(looked = true, lost = true) }
        says("My-PC has no apps to show.") { ui = AppsUi(emptyList(), looked = true) }
        says("Can't reach My-PC. Its apps show here once it is back.") {
            ui = AppsUi(looked = true)
            reach = Reach.Away
        }
    }

    @Test
    fun what_came_of_a_tap_is_said_in_the_words_of_the_design() {
        show()
        for ((said, words) in listOf(
            Said.Opening("Calculator") to "Opening Calculator on My-PC",
            Said.Locked to "My-PC is locked. Unlock it first.",
            Said.Gone("Calculator") to "Calculator is no longer on My-PC",
            Said.NoAnswer to "My-PC did not answer",
        )) {
            ui = ui.copy(said = Saying(said))
            compose.waitForIdle()
            val node = compose.onNodeWithText(words).fetchSemanticsNode()
            assertTrue("read aloud", SemanticsProperties.LiveRegion in node.config)
        }
    }

    @Test
    fun a_tap_on_the_message_opens_nothing_under_it() {
        ui = AppsUi(many(200), looked = true, said = Saying(Said.Locked))
        show()
        // A finger on any part of it.
        compose.onNodeWithTag("message").performTouchInput {
            for (x in listOf(0.1f, 0.4f, 0.6f, 0.9f)) for (y in listOf(0.1f, 0.9f)) click(percentOffset(x, y))
        }
        compose.waitForIdle()
        assertEquals(emptyList<String>(), opened)
    }

    @Test
    fun the_grid_keeps_its_place_when_icons_and_a_new_list_come() {
        ui = AppsUi(many(200), looked = true)
        show()
        compose.onNodeWithTag("apps").performScrollToIndex(80)
        compose.waitForIdle()
        fun top() = tile("App 90").getUnclippedBoundsInRoot().top
        val before = top()
        val picture = ImageBitmap(96, 96)
        ui = ui.copy(icons = ui.apps!!.associate { it.id to AppIcon(0, picture) })
        compose.waitForIdle()
        assertEquals(before, top())
        // Four more above: one whole row, and nothing on the screen moves.
        ui = ui.copy(apps = (1..4).map { PcApp("%016x".format(it), "Aa $it", 0) } + ui.apps!!)
        compose.waitForIdle()
        assertEquals(before, top())
        // With one more the apps move on by one place, and the first of the screen stays in its row.
        fun firstRow() = compose.onNodeWithTag("apps").fetchSemanticsNode().children
            .filter { it.boundsInRoot.bottom > 0 }.minOf { it.boundsInRoot.top }
        val row = firstRow()
        ui = ui.copy(apps = ui.apps!!.withNew())
        compose.waitForIdle()
        assertEquals(row, firstRow())
        assertTrue(tile("App 90").getUnclippedBoundsInRoot().top - before in 0.dp..150.dp)
    }

    @Test
    fun at_the_top_the_first_row_stays_when_one_app_is_new() {
        ui = AppsUi(many(200), looked = true)
        show()
        val before = tile("App 1").getUnclippedBoundsInRoot()
        ui = ui.copy(apps = ui.apps!!.withNew())
        compose.waitForIdle()
        assertEquals(before, tile("App 1").getUnclippedBoundsInRoot())
        // One before all others is seen, not hidden above.
        ui = ui.copy(apps = listOf(PcApp("%016x".format(1), "Aa", 0)) + ui.apps!!)
        compose.waitForIdle()
        assertEquals(before, tile("Aa").getUnclippedBoundsInRoot())
    }

    @Test
    fun a_list_that_keeps_failing_is_said_over_the_kept_one() {
        ui = ui.copy(lost = true)
        show()
        // Once is no news.
        compose.onNodeWithTag("message").assertDoesNotExist()
        compose.mainClock.advanceTimeBy(2_500)
        compose.onNodeWithText("My-PC did not answer. Trying again.").assertExists()
        tile("Music").assertIsEnabled()
        ui = ui.copy(lost = false)
        compose.waitForIdle()
        compose.onNodeWithTag("message").assertDoesNotExist()
    }

    @Test
    fun a_question_lost_once_does_not_flash_a_message() {
        show()
        compose.mainClock.advanceTimeBy(10_000)
        compose.mainClock.autoAdvance = false
        ui = ui.copy(lost = true)
        repeat(20) {
            compose.mainClock.advanceTimeByFrame()
            compose.onNodeWithTag("message").assertDoesNotExist()
        }
    }

    private fun arrowEmptiesTheSearch() {
        show()
        compose.onNodeWithTag("search").performTextInput("zzz")
        compose.onNodeWithText("No app with that name").assertExists()
        compose.onNodeWithContentDescription("Back").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("All apps").assertExists()
        assertEquals(0, left)
        compose.onNodeWithContentDescription("Back").performClick()
        assertEquals(1, left)
    }

    @Test
    fun the_arrow_empties_the_search_before_it_leaves() = arrowEmptiesTheSearch()

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun the_arrow_empties_the_search_lying_down_too() = arrowEmptiesTheSearch()

    @Test
    fun at_the_top_a_new_pin_is_seen() {
        ui = AppsUi(many(200), looked = true)
        show()
        ui = ui.copy(pins = listOf(ui.apps!![7].id))
        compose.waitForIdle()
        val heading = compose.onNodeWithText("Pinned").getUnclippedBoundsInRoot()
        assertTrue("$heading", heading.top > compose.onNodeWithTag("search").getUnclippedBoundsInRoot().bottom)
    }

    @Test
    fun icons_are_wanted_only_for_what_is_near_the_screen() {
        ui = AppsUi(many(400), looked = true)
        show()
        assertEquals(ui.apps!![0].id, wanted.first())
        assertTrue("${wanted.size}", wanted.size in 30..90)
        compose.onNodeWithTag("apps").performScrollToIndex(300)
        compose.waitForIdle()
        val at = wanted.map { id -> ui.apps!!.indexOfFirst { it.id == id } }
        assertTrue("$at", at.min() > 270 && at.max() < 390)
    }

    private fun columns(): Int {
        val top = tile("Browser").getUnclippedBoundsInRoot().top
        return SampleApps.count { app ->
            compose.onAllNodesWithContentDescription("${app.name}, opens on My-PC").fetchSemanticsNodes().isNotEmpty() &&
                tile(app.name).getUnclippedBoundsInRoot().top == top
        }
    }

    @Test
    @Config(qualifiers = "w360dp-h740dp-xhdpi")
    fun four_in_a_row_at_360_and_fewer_with_large_text() {
        show()
        assertEquals(4, columns())
        text = 1.3f
        compose.waitForIdle()
        assertEquals(4, columns())
        text = 2f
        compose.waitForIdle()
        assertEquals(2, columns())
    }

    @Test
    fun four_in_a_row_at_412() {
        show()
        assertEquals(4, columns())
    }

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun more_in_a_row_lying_down() {
        show()
        assertEquals(9, columns())
    }

    private fun assertTargets() {
        val all = compose.onAllNodes(hasClickAction() or SemanticsMatcher.keyIsDefined(SemanticsActions.SetText))
        for (i in all.fetchSemanticsNodes().indices) {
            val size = all[i].getUnclippedBoundsInRoot()
            assertTrue("$size", size.width >= 48.dp && size.height >= 48.dp)
        }
    }

    @Test
    fun everything_that_is_touched_is_large_enough_and_has_a_name() {
        show()
        // The hint is its name only while it is empty: then what was typed is read.
        compose.onNodeWithContentDescription("Search apps on My-PC").assertExists()
        compose.onNodeWithTag("search").performTextInput("c")
        compose.waitForIdle()
        assertTargets()
        compose.onNodeWithContentDescription("Search apps on My-PC").assertDoesNotExist()
        for (name in listOf("Back", "Clear", "Calculator, opens on My-PC")) {
            compose.onNodeWithContentDescription(name).assertExists()
        }
        compose.onNode(isHeading() and hasText("Open an app")).assertExists()
        // The name is said once, not once more by the label under the icon.
        compose.onNodeWithText("Calculator", useUnmergedTree = true).assertDoesNotExist()
        tile("Calculator").performTouchInput { longClick() }
        compose.waitForIdle()
        assertTargets()
    }

    /** The page with its own feed, before a PC that answers at once. */
    private inner class Live(var apps: List<PcApp> = SampleApps) : AppsPort {
        val asked = mutableListOf<String>()
        val sent = mutableListOf<Command>()
        /** The feed's clock. */
        var now = 10_000L
        var link by mutableStateOf(LinkUi(Phase.Online, "My-PC", SampleState.copy(apps = true)))
        var there by mutableStateOf(true)
        private var rev = 0L

        override fun open() = Answer.Ok(1L).also { asked += "open" }
        override fun list(handle: Long, seen: Long) = Answer.Ok(PcApps(++rev, apps)).also { asked += "list" }
        override fun icons(handle: Long, ids: List<String>): Answer<Map<String, ByteArray?>> =
            Answer.Ok(ids.associateWith { null }).also { asked += "icons" }
        override fun cut(handle: Long) {
            asked += "cut"
        }

        private val store = PcStore(folder.newFolder("pc"), FlipBox())
            .apply { savePaired("""{"pc":"ab","name":"My-PC"}""") }
        private val feed = AppsFeed(
            this, AppShelf(folder.newFolder("kept"), folder.newFolder("cache"), store::record),
            { sent += it; Answer.Ok(PcState()) },
            CoroutineScope(SupervisorJob() + Dispatchers.Unconfined), Dispatchers.Unconfined, { now }, { null },
        )

        fun show() {
            compose.setContent { TetherTheme(dark = true) { if (there) AppsTab(link, { feed }) {} } }
            compose.waitForIdle()
        }

        /** What was asked while [change] was made, and that all of it was over at the end. */
        fun during(change: () -> Unit): List<String> {
            asked.clear()
            change()
            compose.waitForIdle()
            return asked.toList()
        }

        /** The PC has other apps now, and the page hears of it. */
        fun change(apps: List<PcApp>) {
            this.apps = apps
            compose.runOnUiThread { feed.refresh() }
            compose.waitForIdle()
        }

        fun opened() = sent.map { (it as Command.OpenApp).id }
    }

    private fun toBackground() = compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
    private fun toFront() = compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)

    @Test
    fun the_pc_is_asked_only_while_the_page_is_on_the_screen() {
        val pc = Live().apply { there = false }
        pc.show()
        assertEquals(emptyList<String>(), pc.asked)
        assertEquals(listOf("open", "list", "icons"), pc.during { pc.there = true }.distinct())
        tile("Music").assertIsEnabled()
        assertEquals(listOf("cut"), pc.during { pc.there = false }.distinct())
        assertEquals("open", pc.during { pc.there = true }.first())
        // The app is left, with the page still in it.
        assertEquals(listOf("cut"), pc.during { toBackground() }.distinct())
        assertEquals("open", pc.during { toFront() }.first())
        // No PC to ask.
        assertEquals(listOf("cut"), pc.during { pc.link = LinkUi(Phase.Off, "My-PC", null, SampleState) }.distinct())
        tile("Music").assertIsNotEnabled()
    }

    @Test
    fun a_pc_that_took_the_right_away_meanwhile_is_not_asked() {
        val pc = Live()
        pc.show()
        pc.during { toBackground() }
        assertEquals(emptyList<String>(), pc.during { pc.link = LinkUi(Phase.Online, "My-PC", SampleState) })
        assertEquals(emptyList<String>(), pc.during { toFront() })
        // Given again, with the page still there.
        val given = LinkUi(Phase.Online, "My-PC", SampleState.copy(apps = true))
        assertEquals("open", pc.during { pc.link = given }.first())
    }

    /** One new app, between "App 4" and "App 5". */
    private fun List<PcApp>.withNew() = (this + PcApp("%016x".format(45), "New", 0)).sortedBy { it.id }

    @Test
    fun a_new_list_never_puts_another_app_under_the_finger() {
        val pc = Live(many(30))
        pc.show()
        val place = tile("App 5").fetchSemanticsNode().boundsInRoot
        fun tap() {
            compose.onRoot().performTouchInput { click(place.center) }
            compose.waitForIdle()
        }
        pc.change(many(30).withNew())
        assertEquals(place, tile("New").fetchSemanticsNode().boundsInRoot)
        pc.now += 499
        tap()
        assertEquals(emptyList<String>(), pc.opened())
        compose.onNodeWithTag("message").assertDoesNotExist()
        // By now the person has seen what is there.
        pc.now += 1
        tap()
        assertEquals(listOf("%016x".format(45)), pc.opened())
    }

    @Test
    fun a_list_in_the_same_order_and_the_sheet_wait_for_nothing() {
        val pc = Live(many(30))
        pc.show()
        pc.change(many(30, stamp = 7))
        tile("App 5").performClick()
        assertEquals(1, pc.opened().size)
        pc.now += 5_000
        pc.change(many(30).withNew())
        tile("App 6").performTouchInput { longClick() }
        // It names the app it opens.
        compose.onNodeWithText("Open on My-PC").performClick()
        compose.waitForIdle()
        assertEquals("%016x".format(60), pc.opened().last())
        assertEquals(2, pc.opened().size)
    }

    private fun home(phase: Phase, state: PcState?, last: PcState?, opened: () -> Unit) = compose.setContent {
        TetherTheme(dark = true) {
            HomeScreen(homeUi(LinkUi(phase, "My-PC", state, last)), HomeActions(apps = opened))
        }
    }

    @Test
    fun home_has_the_row_under_the_timer_when_the_pc_allows_it() {
        var times = 0
        home(Phase.Online, SampleState.copy(apps = true), null) { times++ }
        compose.onNodeWithTag("open an app").performScrollTo().performClick()
        assertEquals(1, times)
        val row = compose.onNodeWithTag("open an app").getUnclippedBoundsInRoot()
        assertTrue(row.top > compose.onNodeWithText("Start timer").getUnclippedBoundsInRoot().bottom)
        assertTrue(row.height >= 48.dp)
    }

    @Test
    fun home_has_no_row_when_it_may_not() {
        home(Phase.Online, SampleState, SampleState.copy(apps = true)) {}
        compose.onNodeWithTag("open an app").assertDoesNotExist()
    }

    @Test
    fun the_row_waits_for_the_pc() {
        home(Phase.Off, null, SampleState.copy(apps = true)) {}
        compose.onNodeWithTag("open an app").performScrollTo().assertIsNotEnabled()
    }
}
