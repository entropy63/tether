package app.tether.phone

import androidx.compose.foundation.layout.Column
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.semantics.SemanticsActions
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.Command
import app.tether.phone.link.LinkCode
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Mixer
import app.tether.phone.link.MixerApp
import app.tether.phone.link.MixerFeed
import app.tether.phone.link.MixerPort
import app.tether.phone.link.MixerUi
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.MixerContent
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.theme.TetherTheme
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

private class FakeMixerPc : MixerPort {
    val opened = CopyOnWriteArrayList<Long>()
    val cut = CopyOnWriteArrayList<Long>()
    val asked = CopyOnWriteArrayList<Pair<Long, Long>>()
    val answers = LinkedBlockingQueue<Answer<Mixer?>>()
    @Volatile private var waiting: Long? = null

    override fun open(): Answer<Long> {
        val handle = opened.size + 1L
        opened += handle
        return Answer.Ok(handle)
    }
    override fun wait(handle: Long, secs: Int, seen: Long): Answer<Mixer?> {
        assertEquals(10, secs)
        waiting = handle
        asked += handle to seen
        val answer = answers.poll(20, TimeUnit.SECONDS) ?: Answer.Error(LinkCode.Unreachable)
        waiting = null
        return answer
    }
    override fun cut(handle: Long) {
        cut += handle
        // As the real one: only a wait on this connection ends by it.
        if (waiting == handle) answers += Answer.Error(LinkCode.Unreachable)
    }
}

@RunWith(RobolectricTestRunner::class)
class MixerTest {
    @get:Rule val compose = createComposeRule()

    private val pc = FakeMixerPc()
    private val feed = MixerFeed(pc, pauses = longArrayOf(20), gapMs = 1)

    @After
    fun stop() = feed.stop()

    private val spotify = MixerApp("a1", "Spotify", 80, playing = true)
    private val list = Mixer(7, listOf(spotify, MixerApp("s", "System sounds", 100, muted = true)))

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 10_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what" }
            Thread.sleep(5)
        }
    }

    @Test
    fun nothing_is_asked_until_the_menu_opens_and_nothing_after_it_closes() {
        Thread.sleep(50)
        assertTrue(pc.opened.isEmpty())
        feed.start()
        until("asked") { pc.asked.size == 1 }
        assertEquals(1L to 0L, pc.asked[0])
        pc.answers += Answer.Ok(list)
        until("asked for the next") { pc.asked.size == 2 }
        assertEquals(1L to 7L, pc.asked[1])
        assertEquals(MixerUi(list.apps, 7), feed.ui.value)
        // No change: the list stays and is asked about again.
        pc.answers += Answer.Ok(null)
        until("again") { pc.asked.size == 3 }
        assertEquals(list.apps, feed.ui.value.apps)

        feed.stop()
        assertEquals(listOf(1L), pc.cut.toList().distinct())
        Thread.sleep(100)
        assertEquals(1, pc.opened.size)
        assertEquals(3, pc.asked.size)
        feed.start()
        Thread.sleep(50)
        assertEquals("a stopped feed stays stopped", 1, pc.opened.size)
    }

    @Test
    fun a_lost_link_keeps_the_list_and_asks_for_it_whole_again() {
        feed.start()
        pc.answers += Answer.Ok(list)
        until("shown") { pc.asked.size == 2 }
        pc.answers += Answer.Error(LinkCode.Unreachable)
        until("a new connection") { pc.asked.size == 3 }
        assertEquals(2L to 0L, pc.asked[2])
        assertTrue(1L in pc.cut)
        assertEquals(MixerUi(list.apps, 7, lost = true), feed.ui.value)
        pc.answers += Answer.Ok(list)
        until("back") { !feed.ui.value.lost }
    }

    @Test
    fun the_cores_list_is_read_with_all_of_its_number() {
        val text = """{"ok":{"rev":18446744073709551605,"apps":[
            {"id":"a1","name":"Spotify","volume":80,"muted":false,"playing":true,"system":false},
            {"id":"a1","name":"Twice","volume":1,"muted":false,"playing":false,"system":false}]}}"""
        val mixer = (Answers.mixer(text) as Answer.Ok).value!!
        // The same 64 bits, as Java's long holds them.
        assertEquals(-11L, mixer.rev)
        assertEquals(listOf(spotify), mixer.apps)
        assertEquals(Answer.Ok(null), Answers.mixer("""{"ok":null}"""))
        assertEquals(Answer.Error(LinkCode.Protocol), Answers.mixer("""{"ok":{"rev":"x","apps":[]}}"""))
        assertTrue((Answers.state("""{"ok":{"mixer":true}}""") as Answer.Ok).value.mixer)
    }

    @Test
    fun each_app_can_be_muted_and_set() {
        val run = mutableListOf<Command>()
        compose.setContent {
            TetherTheme(true) { Column { MixerContent("Ali-PC", MixerUi(list.apps, 7), run::add) } }
        }
        compose.onNodeWithText("Playing · 80%").assertIsDisplayed()
        compose.onNodeWithText("Muted · 100%").assertIsDisplayed()
        compose.onNodeWithContentDescription("Mute Spotify").performClick()
        compose.onNodeWithTag("mute-s").performClick()
        compose.onNodeWithContentDescription("Spotify volume")
            .performSemanticsAction(SemanticsActions.SetProgress) { it(40f) }
        assertEquals(
            listOf(Command.SetAppMuted("a1", true), Command.SetAppMuted("s", false), Command.SetAppVolume("a1", 40)),
            run,
        )
    }

    @Test
    fun the_menu_says_when_it_has_nothing_to_show() {
        compose.setContent { TetherTheme(true) { Column { MixerContent("Ali-PC", MixerUi(emptyList(), 1), {}) } } }
        compose.onNodeWithText("Nothing on the PC is using sound.").assertIsDisplayed()
    }

    @Test
    fun home_offers_the_mixer_only_when_the_pc_has_one() {
        var opened = 0
        val has = androidx.compose.runtime.mutableStateOf(false)
        compose.setContent {
            val state = PcState(volume = 30, muted = false, mixer = has.value)
            TetherTheme(true) {
                HomeScreen(homeUi(LinkUi(Phase.Online, "Ali-PC", state)), HomeActions(mixer = { opened++ }))
            }
        }
        compose.onNodeWithTag("mixer").assertDoesNotExist()
        has.value = true
        compose.onNodeWithTag("mixer").performClick()
        assertEquals(1, opened)
    }
}
