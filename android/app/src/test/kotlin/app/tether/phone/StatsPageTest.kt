package app.tether.phone

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.tether.phone.link.Answer
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcState
import app.tether.phone.link.PcStats
import app.tether.phone.link.Phase
import app.tether.phone.link.Usage
import app.tether.phone.ui.LocalRoom
import app.tether.phone.ui.Room
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.stats.StatsHistory
import app.tether.phone.ui.stats.StatsScreen
import app.tether.phone.ui.stats.StatsTab
import app.tether.phone.ui.stats.StatsUi
import app.tether.phone.ui.stats.rows
import app.tether.phone.ui.theme.TetherTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** What is on the page of Stats, and where, by the room it has. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w1400dp-h1400dp-xhdpi")
class StatsPageTest {
    @get:Rule val compose = createComposeRule()

    private val phone = DpSize(384.dp, 824.dp)
    private val tablet = DpSize(1318.dp, 824.dp)
    private var room by mutableStateOf(phone)
    private var ui by mutableStateOf(StatsUi())
    private var text by mutableStateOf(1f)
    private var direction by mutableStateOf(LayoutDirection.Ltr)

    private fun show() {
        compose.setContent {
            TetherTheme(dark = true) {
                CompositionLocalProvider(
                    LocalDensity provides Density(LocalDensity.current.density, text),
                    LocalLayoutDirection provides direction,
                    LocalRoom provides Room.of(room),
                ) {
                    Box(Modifier.size(room)) { WithBottomBar(Tab.Stats, {}) { StatsScreen(ui, true, false) } }
                }
            }
        }
        compose.waitForIdle()
    }

    private fun pc(stats: PcStats, history: StatsHistory = SampleRigs.minute(stats)) {
        ui = StatsUi(stats, 0, true, history = history)
        compose.waitForIdle()
    }

    private fun top(text: String) = compose.onNodeWithText(text).getUnclippedBoundsInRoot().top
    private fun count(text: String) = compose.onAllNodesWithText(text).fetchSemanticsNodes().size

    @Test
    fun cards_fill_their_rows() {
        assertEquals(listOf(3, 3), rows(6, 3))
        assertEquals(listOf(3, 2), rows(5, 3))
        assertEquals(listOf(2, 2), rows(4, 3))
        assertEquals(listOf(3, 2, 2), rows(7, 3))
        assertEquals(listOf(2, 2, 1), rows(5, 2))
        assertEquals(listOf(1), rows(1, 3))
        assertEquals(emptyList<Int>(), rows(0, 3))
    }

    @Test
    fun one_card_below_the_other_on_a_phone_and_three_beside_each_other_on_a_tablet() {
        show()
        pc(SampleRigs.calm)
        assertTrue(top("Processor") < top("Graphics") && top("Graphics") < top("Memory"))
        assertEquals("the phone has it in the cards", 0, count("Temperature"))
        room = tablet
        compose.waitForIdle()
        assertEquals(top("Processor"), top("Memory"))
        assertEquals(top("Temperature"), top("Disks"))
        compose.onNodeWithText("Processor 46 °C").assertExists()
        compose.onNodeWithText("Graphics 58 °C").assertExists()
        // All of it without scrolling.
        val page = compose.onRoot().fetchSemanticsNode().children
        assertEquals(0f, scrolls(page.first())!!, 0f)
        room = DpSize(659.dp, 824.dp)
        compose.waitForIdle()
        assertEquals(top("Processor"), top("Graphics"))
        assertTrue(top("Memory") > top("Graphics"))
    }

    private fun scrolls(node: SemanticsNode): Float? =
        node.config.getOrNull(SemanticsProperties.VerticalScrollAxisRange)?.maxValue?.invoke()
            ?: node.children.firstNotNullOfOrNull(::scrolls)

    @Test
    fun no_card_for_what_the_pc_cannot_tell() {
        room = tablet
        show()
        pc(SampleRigs.little)
        assertEquals(0, count("Temperature") + count("Graphics"))
        assertEquals(1, count("Disk"))
        pc(SampleRigs.much)
        assertEquals(1, count("Graphics 1"))
        compose.onNodeWithText("Intel UHD Graphics 770").assertExists()
        compose.onNodeWithText("Graphics 1: 58 °C").assertExists()
        listOf("C:", "D:", "E:", "F:", "G:", "H:").forEach { assertEquals(it, 1, count(it)) }
        pc(PcStats(memory = Usage(1, 2)))
        compose.onNodeWithText("50%").assertExists()
        assertEquals(0, count("Network") + count("Temperature") + count("Disk") + count("Processor"))
    }

    @Test
    fun hot_is_a_word_and_not_only_a_colour() {
        show()
        pc(SampleRigs.hot)
        compose.onNodeWithText("Very hot, 96\u00a0°C").assertExists()
        compose.onNodeWithText("Hot, 84\u00a0°C").assertExists()
        // One hot reading is not enough.
        pc(SampleRigs.hot, StatsHistory().apply { add(0, SampleRigs.hot) })
        compose.onNodeWithText("4.9 GHz · 96 °C").assertExists()
        assertEquals(0, count("Very hot, 96\u00a0°C"))
    }

    @Test
    fun the_scale_of_the_network_is_said_only_above_the_least() {
        show()
        pc(SampleRigs.calm)
        compose.onNodeWithText("up to 5 MB/s").assertExists()
        pc(SampleRigs.calm.copy(netDown = 4_000, netUp = 900))
        assertEquals(0, compose.onAllNodesWithText("up to", substring = true).fetchSemanticsNodes().size)
    }

    @Test
    fun a_card_is_read_out_as_one_with_its_minute() {
        show()
        pc(PcStats(cpuPercent = 12, cpuMhz = 3800), StatsHistory().apply {
            add(0, PcStats(cpuPercent = 31))
            add(1_000, PcStats(cpuPercent = 12))
        })
        val card = compose.onNode(hasContentDescription("Last minute, at most 31%")).fetchSemanticsNode().config
        assertEquals(
            listOf("12%", "Processor", "3.8 GHz"),
            card[SemanticsProperties.Text].map { it.text },
        )
    }

    @Test
    fun text_at_200_percent_and_right_to_left_cut_nothing_off() {
        show()
        for (size in listOf(phone, DpSize(320.dp, 711.dp), tablet)) for (way in LayoutDirection.entries) {
            for (stats in listOf(SampleRigs.hot, SampleRigs.much, SampleRigs.hot.copy(cpuPercent = 100))) {
                room = size
                direction = way
                text = 2f
                pc(stats)
                val all = compose.onAllNodes(
                    SemanticsMatcher.keyIsDefined(SemanticsActions.GetTextLayoutResult),
                    useUnmergedTree = true,
                ).fetchSemanticsNodes()
                assertTrue(all.size > 15)
                for (node in all) {
                    val said = node.config[SemanticsProperties.Text].single().text
                    // A long name of a card may end in dots.
                    if (said in listOf("NVIDIA GeForce RTX 4070", "Intel UHD Graphics 770")) continue
                    val laid = mutableListOf<TextLayoutResult>()
                    val _ = node.config[SemanticsActions.GetTextLayoutResult].action!!(laid)
                    val it = laid.single()
                    assertFalse("$said at $size $way", it.isLineEllipsized(it.lineCount - 1) || it.didOverflowHeight)
                }
            }
        }
    }

    @Test
    fun the_pc_is_not_read_while_the_app_is_behind_another() {
        val owner = object : LifecycleOwner { override val lifecycle = LifecycleRegistry.createUnsafe(this) }
        var reads = 0
        owner.lifecycle.currentState = Lifecycle.State.RESUMED
        compose.setContent {
            CompositionLocalProvider(LocalLifecycleOwner provides owner) {
                TetherTheme(dark = true) {
                    StatsTab(
                        LinkUi(Phase.Online, "My-PC", PcState(stats = true)),
                        { reads++; Answer.Ok(SampleRigs.calm) },
                    )
                }
            }
        }
        fun pass(millis: Long) {
            compose.mainClock.advanceTimeBy(millis)
            compose.waitForIdle()
        }
        pass(3_000)
        assertTrue("$reads", reads >= 3)
        compose.runOnUiThread { owner.lifecycle.currentState = Lifecycle.State.CREATED }
        pass(1_000)
        val left = reads
        pass(20_000)
        assertEquals(left, reads)
        assertEquals(0, count("Live"))
        compose.runOnUiThread { owner.lifecycle.currentState = Lifecycle.State.RESUMED }
        pass(2_000)
        assertTrue(reads > left)
        assertEquals(1, count("Live"))
    }
}
