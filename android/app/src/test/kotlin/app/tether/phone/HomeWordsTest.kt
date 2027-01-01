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
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import app.tether.phone.link.DownloadsAre
import app.tether.phone.link.DownloadsCard
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Mic
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.link.Projection
import app.tether.phone.link.SongUi
import app.tether.phone.link.TimerAction
import app.tether.phone.link.TimerState
import app.tether.phone.link.TvSettings
import app.tether.phone.ui.StopWords
import app.tether.phone.ui.home.EditHomeScreen
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeBox
import app.tether.phone.ui.home.HomeLayout
import app.tether.phone.ui.home.HomeLayouts
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.cardText
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** On a narrow phone with large text no word on Home is broken in two, and none is cut. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w360dp-h780dp-xhdpi")
class HomeWordsTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val full = SampleState.copy(
        apps = true, gamepad = true, mixer = true, mic = Mic(80, true),
        tvMode = true, tvSettings = TvSettings(), tvSoundMissing = true, downloads = true,
    )
    private val going = DownloadsCard(1, DownloadsAre.Listed, downloading = 12, percent = 100, speed = 123_400_000)
    private val quiet = DownloadsCard(1, DownloadsAre.Listed, failed = 2, paused = 13, finished = 250)
    private val small = HomeBox.entries.fold(HomeLayout.ONE) { it, box -> it.resized(box, false) }
    private val wide = HomeBox.entries.fold(HomeLayout.ONE) { it, box -> it.resized(box, true) }
    private val none = HomeBox.entries.fold(HomeLayout.ONE) { it, box -> it.removed(box) }

    private var text by mutableStateOf(1f)
    private var phase by mutableStateOf(Phase.Online)
    private var pc: PcState by mutableStateOf(full)
    private var layout by mutableStateOf(HomeLayout.ONE)
    private var song by mutableStateOf<SongUi?>(null)
    private var editing by mutableStateOf(false)
    private var card by mutableStateOf<DownloadsCard?>(going)
    private var stopped by mutableStateOf(false)

    private fun start() = compose.setContent {
        CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, text)) {
            TetherTheme(dark = true) {
                Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                    val ui = homeUi(LinkUi(phase, "My-PC", pc.takeIf { phase == Phase.Online }, pc))
                    if (editing) EditHomeScreen(ui, HomeLayouts(layout), {}, {}, phoneName = "Galaxy S23 Ultra", song = song, downloads = card)
                    else HomeScreen(
                        ui, HomeActions(), phoneName = "Galaxy S23 Ultra", stopped = stopped, layouts = HomeLayouts(layout),
                        song = song, downloads = card,
                    )
                }
            }
        }
    }

    /** What is wrong with the texts as they stand now. */
    private fun faults(): List<String> {
        compose.waitForIdle()
        return compose.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsActions.GetTextLayoutResult), useUnmergedTree = true)
            .fetchSemanticsNodes().mapNotNull { node ->
                val laid = mutableListOf<TextLayoutResult>()
                val _ = node.config[SemanticsActions.GetTextLayoutResult].action!!(laid)
                val it = laid.single()
                val words = it.layoutInput.text.text
                // A song is called what it is called, and keeps to its one line.
                if (words == Ferry.title || words == Ferry.artist) return@mapNotNull null
                val lines = 0 until it.lineCount
                val broken = lines.any { line ->
                    val end = it.getLineEnd(line)
                    end in 1 until words.length && !words[end - 1].isWhitespace() && !words[end].isWhitespace()
                }
                when {
                    lines.any(it::isLineEllipsized) -> "cut: $words"
                    broken -> "broken: " + lines.joinToString("|") { l -> words.substring(it.getLineStart(l), it.getLineEnd(l)) }
                    else -> null
                }
            }
    }

    /** Cut at the usual size too, and that one is left as it was. */
    private val known = setOf("", "edit ").map { "1.0 small ${it}song: cut: Second screen only" }.toSet()

    private fun check(vararg sizes: Float) {
        start()
        val found = buildList {
            fun look(how: String) {
                for (size in sizes) for ((name, its) in listOf("usual" to HomeLayout.ONE, "small" to small, "wide" to wide, "none" to none)) {
                    text = size
                    layout = its
                    for (edit in listOf(false, true)) {
                        editing = edit
                        faults().forEach { add("$size $name ${if (edit) "edit " else ""}$how: $it") }
                    }
                }
            }
            look("on")
            pc = full.copy(timer = TimerState(TimerAction.ShutDown, 86_400, 86_399), tvMode = false, mic = Mic(80, false))
            look("timer")
            pc = full.copy(projection = Projection.SecondOnly)
            song = SongUi(Ferry, 0, null)
            look("song")
            song = null
            pc = full
            for (it in DownloadsAre.entries.map { DownloadsCard(1, it) } + quiet + quiet.copy(unpacking = 3) +
                quiet.copy(waiting = 4) + DownloadsCard(1, DownloadsAre.NotRunning, starting = true) + null) {
                card = it
                look("downloads ${it?.let(::cardText)}")
            }
            card = going
            stopped = true
            look("stopped")
            stopped = false
            for (it in Phase.entries - Phase.Online) {
                phase = it
                look("$it")
            }
        }
        assertEquals(emptyList<String>(), found.distinct() - known)
    }

    @Test fun at_130_percent() = check(1.3f)

    @Test fun at_other_sizes_up_to_200_percent() = check(1f, 1.15f, 1.31f, 1.5f, 1.8f, 2f)

    /** Above every box, whichever is the first. */
    @Test
    fun the_line_that_tether_is_stopped_stands_above_the_downloads() {
        stopped = true
        start()
        val first = HomeBox.entries.filter { it != HomeBox.Downloads }.fold(HomeLayout.ONE) { it, box -> it.removed(box) }
        for (size in listOf(1f, 1.3f, 2f)) for (wide in listOf(true, false)) {
            text = size
            layout = first.resized(HomeBox.Downloads, wide)
            compose.waitForIdle()
            val button = compose.onNodeWithText(StopWords.ON).getBoundsInRoot()
            val words = compose.onNodeWithText(StopWords.NOW).getBoundsInRoot()
            val box = compose.onNodeWithTag("downloads").getBoundsInRoot()
            assertTrue("$size $wide", maxOf(button.bottom, words.bottom) <= box.top && box.top > 0.dp)
            assertEquals(emptyList<String>(), faults())
        }
    }

    @Test
    fun pictures() {
        stopped = true
        start()
        for (size in listOf(1f, 1.3f, 2f)) for ((name, its) in listOf("usual" to HomeLayout.ONE, "small" to small)) {
            text = size
            layout = its
            for (edit in listOf(false, true)) {
                editing = edit
                for (down in 0..2) {
                    compose.onAllNodes(hasScrollAction()).onFirst()
                        .performSemanticsAction(SemanticsActions.ScrollBy) { val _ = it(0f, if (down == 0) -9_000f else 1_200f) }
                    compose.waitForIdle()
                    captureScreenRoboImage(
                        "${System.getProperty("tether.shots")}/words-$name${if (edit) "-edit" else ""}-${(size * 100).toInt()}-$down.png",
                    )
                }
            }
        }
    }
}
