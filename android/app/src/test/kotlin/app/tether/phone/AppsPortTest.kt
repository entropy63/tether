package app.tether.phone

import android.graphics.Bitmap
import android.graphics.Color
import app.tether.phone.apps.LinkAppsPort
import app.tether.phone.apps.decodeIcon
import app.tether.phone.data.PcStore
import app.tether.phone.link.Answer
import app.tether.phone.link.Link
import app.tether.phone.link.LinkCode
import app.tether.phone.link.Network
import app.tether.phone.link.PcApp
import app.tether.phone.link.PcApps
import java.io.ByteArrayOutputStream
import java.lang.reflect.Proxy
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.GraphicsMode

/** The PC's apps between the page and the core: the calls themselves, and a real picture. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class AppsPortTest {
    @get:Rule val folder = TemporaryFolder()

    private val a = "9f2c51d07a3be846"
    private val b = "00000000000000b2"
    private val calls = mutableListOf<String>()

    /** Any call but those below is a mistake. */
    private val none = Proxy.newProxyInstance(Link::class.java.classLoader, arrayOf(Link::class.java)) { _, call, _ ->
        error("${call.name} was called")
    } as Link
    private val link = object : Link by none {
        override fun open(identity: ByteArray, record: String): String {
            calls += "open ${identity.decodeToString()} $record"
            return """{"ok":{"handle":5,"record":{}}}"""
        }
        override fun apps(handle: Long, seen: Long): String {
            calls += "apps $handle $seen"
            return """{"ok":{"rev":7,"apps":[{"id":"$a","name":"Music","stamp":1}]}}"""
        }
        override fun appIcons(handle: Long, ids: String): String {
            calls += "icons $handle $ids"
            return """{"ok":[{"id":"$a","png":null}]}"""
        }
        override fun cut(handle: Long) {
            calls += "cut $handle"
        }
    }
    private val network = object : Network {
        var on = true
        override fun useWifi() = on
        override fun watch(onChange: () -> Unit) = Unit
        override fun stopWatching() = Unit
    }
    private val store by lazy { PcStore(folder.newFolder("pc"), FlipBox()) }
    private var allowed = true
    private val port by lazy { LinkAppsPort(link, store, network) { allowed } }
    private val record = """{"pc":"ab","name":"My-PC"}"""

    private fun pair() {
        store.saveIdentity("me".toByteArray())
        store.savePaired(record)
    }

    @Test
    fun the_core_is_asked_in_its_own_words() {
        pair()
        assertEquals(Answer.Ok(5L), port.open())
        assertEquals(Answer.Ok(PcApps(7, listOf(PcApp(a, "Music", 1)))), port.list(5, -11))
        assertEquals(Answer.Ok(mapOf(a to null)), port.icons(5, listOf(a, b)))
        port.cut(5)
        assertEquals(listOf("open me $record", "apps 5 -11", """icons 5 ["$a","$b"]""", "cut 5"), calls)
    }

    @Test
    fun without_a_pc_a_network_or_the_permission_nothing_is_opened() {
        assertEquals(Answer.Error(LinkCode.NotPaired), port.open())
        pair()
        allowed = false
        assertEquals(Answer.Error(LinkCode.Unreachable), port.open())
        allowed = true
        network.on = false
        assertEquals(Answer.Error(LinkCode.Unreachable), port.open())
        network.on = true
        store.forgotten = true
        assertEquals(Answer.Error(LinkCode.NotPaired), port.open())
        assertEquals(emptyList<String>(), calls)
    }

    @Test
    fun a_real_icon_is_decoded_and_a_cut_off_one_is_not() {
        val bitmap = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888)
        // Not one plain colour, so that a cut takes some of the picture with it.
        for (x in 0 until 96) for (y in 0 until 96) bitmap.setPixel(x, y, Color.rgb(x * 2, y * 2, x * y % 256))
        val png = ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
        val icon = decodeIcon(png)
        assertNotNull(icon)
        assertEquals(96 to 96, icon!!.width to icon.height)
        for (left in listOf(png.size - 1, png.size - 12, png.size / 2, 40, 0)) {
            assertNull("$left of ${png.size} bytes", decodeIcon(png.copyOf(left)))
        }
    }
}
