package app.tether.phone

import app.tether.phone.data.PcStore
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.NativeLink
import app.tether.phone.link.Network
import app.tether.phone.screen.LinkScreenPort
import app.tether.phone.screen.PcSize
import app.tether.phone.screen.PcSizes
import app.tether.phone.screen.Quality
import app.tether.phone.screen.ScreenOpened
import app.tether.phone.screen.ShapeNow
import java.io.File
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assume.assumeNotNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/**
 * The PC's sizes, and the wish for one, through the real core to a pretend PC on this machine:
 * no screen of it is touched. Runs only with `-PhostNativeTest=true`.
 */
@RunWith(RobolectricTestRunner::class)
class PcResolutionNativeTest {
    @get:Rule val folder = TemporaryFolder()

    private val link = NativeLink()
    private lateinit var fake: Process
    private lateinit var store: PcStore
    private lateinit var port: LinkScreenPort

    @Before
    fun pair() {
        val program = System.getProperty("tether.fakePc")
        assumeNotNull(program)
        val pcFolder = folder.newFolder("pc")
        fake = ProcessBuilder(program, "127.0.0.1", pcFolder.path).inheritIO().start()
        val qr = File(pcFolder, "qr.txt")
        within(20_000, "the pretend PC") { qr.length() > 0 }
        store = PcStore(folder.newFolder("phone"), FlipBox())
        val identity = link.newIdentity()
        store.saveIdentity(identity)
        store.savePaired((Answers.record(link.pair(identity, qr.readText().trim(), "Test phone")) as Answer.Ok).value)
        val wifi = object : Network {
            override fun useWifi() = true
            override fun watch(onChange: () -> Unit) = Unit
            override fun stopWatching() = Unit
        }
        port = LinkScreenPort(link, store, wifi) { true }
    }

    @After
    fun stop() {
        if (::fake.isInitialized) fake.destroy()
    }

    @Test
    fun the_sizes_and_the_wish_for_one_reach_the_pc() {
        val opened = Answers.open(link.open(store.identity()!!, store.record()!!)) as Answer.Ok
        assertEquals(true, (Answers.state(link.state(opened.value.handle)) as Answer.Ok).value.pcSize)
        link.close(opened.value.handle)

        val sizes = port.sizes(null)
        assertNull(sizes.why)
        assertEquals(listOf("2560 x 1440", "1920 x 1200", "1920 x 1080", "1280 x 720"), sizes.list.map { it.size.words })
        assertEquals(listOf(true, false, false, false), sizes.list.map { it.saved && it.own })

        fun asked(size: PcSize?): ShapeNow? {
            val viewing = port.open(Quality.WIFI.ask(null, size = size)) as ScreenOpened.Ok
            port.cut(viewing.handle)
            return viewing.info.shape
        }
        assertEquals(ShapeNow.Matched, asked(PcSize(1920, 1080)))
        assertNull(asked(null))
        fake.destroy()
        fake.waitFor()
        assertEquals(PcSizes(why = ShapeNow.Failed), port.sizes(null))
    }
}
