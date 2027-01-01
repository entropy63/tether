package app.tether.phone

import android.app.NotificationManager
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Intent
import android.database.MatrixCursor
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.os.PowerManager
import android.provider.OpenableColumns
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.junit4.v2.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import app.tether.phone.clip.ClipNative
import app.tether.phone.clip.ClipboardEngine
import app.tether.phone.clip.Notices
import app.tether.phone.clip.ShareActivity
import app.tether.phone.data.PcStore
import app.tether.phone.link.Dialer
import app.tether.phone.link.Link
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Network
import app.tether.phone.link.PcRepository
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.ui.StopWords
import app.tether.phone.ui.home.HomeBox
import java.io.File
import java.lang.reflect.Proxy
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.flow.MutableStateFlow
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ActivityController
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowDialog
import org.robolectric.shadows.ShadowToast

/** Another app's file. It counts how often it was opened. */
class CountingProvider : ContentProvider() {
    val opened = AtomicInteger()
    lateinit var file: File
    override fun onCreate() = true
    override fun getType(uri: Uri) = "application/octet-stream"
    override fun query(uri: Uri, projection: Array<String>?, s: String?, a: Array<String>?, o: String?) =
        MatrixCursor(arrayOf(OpenableColumns.DISPLAY_NAME)).apply { addRow(arrayOf(uri.lastPathSegment)) }
    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        opened.incrementAndGet()
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
    }
    override fun insert(uri: Uri, values: ContentValues?) = null
    override fun update(uri: Uri, values: ContentValues?, s: String?, a: Array<String>?) = 0
    override fun delete(uri: Uri, s: String?, a: Array<String>?) = 0
}

/** The app as it is put together, with a PC that has downloads: what is asked when, sharing, and the notice. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class DownloadsAppTest {
    @get:Rule val compose = createEmptyComposeRule()
    @get:Rule val folder = TemporaryFolder()

    private val app get() = RuntimeEnvironment.getApplication() as TetherApp

    /** What the PC was asked about downloads, by the name of the call; and what the clipboard was given. */
    private val asked = CopyOnWriteArrayList<String>()
    private val kept = CopyOnWriteArrayList<String>()
    private val cut = CopyOnWriteArrayList<Long>()
    private val news = LinkedBlockingQueue<String>()
    /** What `waitNews` was asked from. */
    private val marks = CopyOnWriteArrayList<Long>()
    private val torrents = CopyOnWriteArrayList<ByteArray>()
    @Volatile private var state = PcState(downloads = true)
    @Volatile private var over = false
    private val handles = AtomicInteger()

    /** A wait that brings nothing, until its connection is cut or the test is over. */
    private fun held(handle: Long): String {
        while (!over && handle !in cut) Thread.sleep(5)
        return """{"error":"unreachable"}"""
    }

    private val link = Proxy.newProxyInstance(Link::class.java.classLoader, arrayOf(Link::class.java)) { _, call, args ->
        val handle = args?.firstOrNull() as? Long ?: 0
        when (call.name) {
            "open", "dial" -> """{"ok":{"handle":${handles.incrementAndGet()},"record":{"pc":"ab","name":"My-PC"}}}"""
            "state" -> """{"ok":${state.toJson()}}"""
            "cut", "close" -> Unit.also { cut += handle }
            "downloadsWait" -> {
                asked += call.name
                if (args!![2] == 0L) """{"ok":{"rev":1,"is":"list","full":true,"finished":0}}""" else held(handle)
            }
            "downloadsCard" -> {
                asked += call.name
                if (args!![2] == 0L) """{"ok":{"rev":1,"is":"list","downloading":2}}""" else held(handle)
            }
            "waitNews" -> {
                asked += call.name
                marks += args!!.last() as Long
                var said = news.poll(5, TimeUnit.MILLISECONDS)
                while (said == null && !over && handle !in cut) said = news.poll(5, TimeUnit.MILLISECONDS)
                said ?: """{"error":"unreachable"}"""
            }
            "downloadsTorrent" -> """{"ok":{"is":"look","look":"a3"}}""".also {
                asked += call.name
                torrents += args!![1] as ByteArray
            }
            "downloads" -> {
                asked += call.name + " " + JSONObject(args!![1] as String).getString("do")
                if ("look_result" in asked.last()) held(handle) else """{"ok":{"is":"look","look":"a3"}}"""
            }
            "waitRing", "waitWatching", "songWait" -> held(handle)
            "songPicture" -> ByteArray(0)
            else -> """{"error":"unreachable"}"""
        }
    } as Link

    private val clip = Proxy.newProxyInstance(ClipNative::class.java.classLoader, arrayOf(ClipNative::class.java)) { _, call, args ->
        when (call.name) {
            "clipOpen" -> """{"ok":{"damaged":0}}"""
            "clipCall" -> {
                val request = JSONObject(args!![0] as String)
                when (request.getString("op")) {
                    "add_text" -> kept += request.getString("text")
                    "add_files" -> kept += "file " + request.getJSONArray("paths").getString(0).replace('\\', '/').substringAfterLast('/')
                }
                if (request.getString("op").startsWith("add_")) """{"ok":{"id":"a1"}}""" else """{"ok":null}"""
            }
            "clipImage", "clipThumb" -> ByteArray(0)
            "close" -> Unit
            else -> """{"error":"unreachable"}"""
        }
    } as ClipNative

    private val network = object : Network {
        override fun useWifi() = true
        override fun watch(onChange: () -> Unit) {}
        override fun stopWatching() {}
    }

    private fun put(what: String, value: Any) =
        TetherApp::class.java.getDeclaredField("$what\$delegate").apply { isAccessible = true }.set(app, lazyOf(value))

    private lateinit var engine: ClipboardEngine
    private lateinit var files: CountingProvider
    private val shown = mutableListOf<ActivityController<out ComponentActivity>>()

    @Before
    fun paired() {
        val store = PcStore(folder.newFolder("pc"), FlipBox())
        store.saveIdentity(byteArrayOf(1, 2, 3))
        store.savePaired("""{"pc":"ab","name":"My-PC"}""")
        put("store", store)
        put("link", Dialer(link, network))
        engine = ClipboardEngine(app, FlipBox(), clip, store, network, link)
        put("clipboard", engine)
        // Robolectric's own network has no abilities.
        val wires = app.getSystemService(ConnectivityManager::class.java)
        val able = NetworkCapabilities().also {
            shadowOf(it).addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            shadowOf(it).addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
        }
        wires.activeNetwork?.let { shadowOf(wires).setNetworkCapabilities(it, able) }
        shadowOf(app).grantPermissions("android.permission.ACCESS_LOCAL_NETWORK")
        files = Robolectric.buildContentProvider(CountingProvider::class.java).create("org.example.files").get()
        files.file = folder.newFile().apply { writeBytes(ByteArray(40) { 7 }) }
    }

    @After
    fun end() {
        over = true
        shown.forEach { runCatching { it.pause().stop().destroy() } }
        runCatching { engine.serviceStopped() }
    }

    /** What the PC last said, without having asked it. */
    @Suppress("UNCHECKED_CAST")
    private fun says(now: PcState) {
        state = now
        val ui = PcRepository::class.java.getDeclaredField("_ui").apply { isAccessible = true }
            .get(app.repository) as MutableStateFlow<LinkUi>
        ui.value = LinkUi(Phase.Online, "My-PC", now, now)
        idle()
    }

    private fun idle() {
        shadowOf(Looper.getMainLooper()).idle()
        compose.waitForIdle()
    }

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 15_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what; asked $asked, kept $kept" }
            idle()
            Thread.sleep(5)
        }
    }

    /** Long enough for something that must not happen. */
    private fun meanwhile() = repeat(20) {
        idle()
        Thread.sleep(5)
    }

    private fun SemanticsNodeInteraction.there() = runCatching { assertExists() }.isSuccess

    // Sharing.

    private val page = "https://example.org/a.iso"
    private val magnet = "magnet:?xt=urn:btih:abc"
    private val torrent = Uri.parse("content://org.example.files/maps.torrent")
    private fun text(text: String) = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
    private fun file() = Intent(Intent.ACTION_SEND).setType("application/octet-stream").putExtra(Intent.EXTRA_STREAM, torrent)
    private fun view(address: Uri, type: String? = null) = Intent(Intent.ACTION_VIEW).setDataAndType(address, type)

    private fun share(intent: Intent): ShareActivity {
        val activity = Robolectric.buildActivity(ShareActivity::class.java, intent)
        shown += activity
        activity.setup()
        return activity.get()
    }

    private fun question() = compose.onNodeWithText("Send to the clipboard")

    @Test
    fun a_share_goes_straight_to_the_clipboard_unless_the_pc_shows_downloads() {
        for (downloads in listOf(null, false)) {
            says(PcState(downloads = downloads))
            kept.clear()
            val window = share(text(page))
            until("kept with $downloads") { kept.toList() == listOf(page) && window.isFinishing }
            assertFalse(question().there())
            val second = share(file())
            until("the file with $downloads") { kept.toList() == listOf(page, "file maps.torrent") && second.isFinishing }
            assertFalse(question().there())
        }
        assertEquals("the PC was asked nothing", emptyList<String>(), asked.toList())
    }

    @Test
    fun what_is_no_link_goes_there_with_downloads_too() {
        says(PcState(downloads = true))
        val window = share(text("see $page"))
        until("kept") { kept.toList() == listOf("see $page") && window.isFinishing }
        assertTrue(asked.isEmpty())
    }

    @Test
    fun with_downloads_nothing_is_read_or_kept_before_the_choice() {
        says(PcState(downloads = true))
        val window = share(file())
        until("the question") { question().there() }
        compose.onNodeWithText("maps.torrent").assertExists()
        meanwhile()
        assertEquals("opened", 0, files.opened.get())
        assertTrue(kept.isEmpty() && asked.isEmpty())
        question().performClick()
        until("kept") { kept.toList() == listOf("file maps.torrent") && window.isFinishing }
        assertEquals(1, files.opened.get())
        assertTrue(asked.isEmpty())
    }

    @Test
    fun the_torrent_is_read_once_download_is_chosen() {
        says(PcState(downloads = true))
        share(file())
        val download = compose.onNodeWithText("Download on My-PC")
        until("the question") { download.there() }
        assertEquals(0, files.opened.get())
        download.performClick()
        until("sent") { "downloads look_result" in asked }
        assertEquals(1, files.opened.get())
        assertEquals(listOf(40), torrents.map { it.size })
        assertTrue("nothing of it is in the clipboard", kept.isEmpty())
    }

    /** A web page can open a magnet with Tether: it gets nowhere without the person. */
    @Test
    fun what_is_opened_always_asks_first() {
        for (downloads in listOf(null, false)) {
            says(PcState(downloads = downloads))
            kept.clear()
            val window = share(view(Uri.parse(magnet)))
            until("the question with $downloads") { question().there() }
            compose.onNodeWithText("Download on My-PC").assertDoesNotExist()
            meanwhile()
            assertTrue(kept.isEmpty())
            question().performClick()
            until("kept with $downloads") { kept.toList() == listOf(magnet) && window.isFinishing }
            shown.removeAt(0).pause().stop().destroy()
            until("gone") { !question().there() }
        }
        assertTrue(asked.isEmpty())
        says(PcState(downloads = true))
        share(view(torrent, "application/x-bittorrent"))
        until("the question") { compose.onNodeWithText("Download on My-PC").there() }
        assertEquals(0, files.opened.get())
    }

    /** As everything else that is shared then: kept on the phone, and that is said. */
    @Test
    fun while_tether_is_stopped_a_shared_link_is_only_kept_and_an_opened_one_still_asks() {
        app.setStopped(true)
        says(PcState(downloads = true))
        ShadowToast.reset()
        val window = share(text(page))
        until("kept") { kept.toList() == listOf(page) && window.isFinishing }
        until("said") { ShadowToast.getTextOfLatestToast() == StopWords.KEPT }
        assertFalse(question().there())

        share(view(Uri.parse(magnet)))
        until("the question") { question().there() }
        compose.onNodeWithText("Download on My-PC").assertDoesNotExist()
        compose.onNodeWithText("${StopWords.NOW}.").assertExists()
        assertEquals(listOf(page), kept.toList())
        question().performClick()
        until("kept too") { kept.toList() == listOf(page, magnet) }
        assertTrue("the PC was asked nothing", asked.isEmpty())
    }

    @Test
    fun what_is_opened_and_is_not_for_the_pc_is_dropped() {
        says(PcState(downloads = true))
        kept.clear()
        val own = Uri.parse("content://app.tether.phone.files/x")
        listOf(view(Uri.parse("file:///data/x.torrent"), "application/x-bittorrent"), view(own, "application/x-bittorrent"), view(Uri.parse("magnet:x")))
            .forEach {
                val window = share(it)
                until("closed") { window.isFinishing }
                assertFalse(question().there())
            }
        assertTrue(kept.isEmpty() && asked.isEmpty())
    }

    @Test
    fun going_elsewhere_ends_a_shared_look_and_a_dark_screen_does_not() {
        says(PcState(downloads = true))
        val window = share(text(magnet))
        until("the question") { compose.onNodeWithText("Download on My-PC").there() }
        compose.onNodeWithText("Download on My-PC").performClick()
        until("it looks") { "downloads look_result" in asked }
        val power = shadowOf(app.getSystemService(PowerManager::class.java))
        power.turnScreenOn(false)
        shown.single().pause().stop()
        assertFalse(window.isFinishing)
        power.turnScreenOn(true)
        shown.single().restart().resume().pause().stop()
        assertTrue(window.isFinishing)
        shown.single().destroy()
        until("the look is given up") { handles.get().toLong() in cut }
    }

    /** The sheet has a window of its own: the activity's guard does not reach it. */
    @Test
    fun nobody_presses_through_something_on_top_of_the_question() {
        says(PcState(downloads = true))
        share(text(page))
        until("the question") { question().there() }
        assertTrue(ShadowDialog.getLatestDialog().window!!.decorView.filterTouchesWhenObscured)
    }

    // The app itself.

    private fun open(intent: Intent = Intent(Intent.ACTION_MAIN)): ActivityController<MainActivity> {
        val main = Robolectric.buildActivity(MainActivity::class.java, intent)
        shown += main
        main.setup()
        idle()
        return main
    }

    private fun box() = compose.onNodeWithTag("downloads")

    @Test
    fun home_asks_for_the_card_only_with_the_box_on_it() {
        app.settings.setHome(app.settings.prefs.value.home.one.removed(HomeBox.Downloads))
        open()
        says(SampleState.copy(downloads = true))
        meanwhile()
        assertFalse(box().there())
        assertEquals("taken off Home", 0, asked.count { it == "downloadsCard" })
        app.settings.setHome(app.settings.prefs.value.home.one.putBack(HomeBox.Downloads))
        until("put back") { box().there() && asked.count { it == "downloadsCard" } == 2 }
        val used = handles.get().toLong()
        app.settings.setHome(app.settings.prefs.value.home.one.removed(HomeBox.Downloads))
        until("taken off again") { used in cut }
        meanwhile()
        assertEquals(2, asked.count { it == "downloadsCard" })
        assertEquals(0, asked.count { it == "downloadsWait" })
    }

    @Test
    fun home_asks_nothing_of_a_pc_that_shows_no_downloads() {
        // What it answers by itself, before anything is put in its mouth.
        state = SampleState.copy(downloads = null)
        open()
        for (downloads in listOf(null, false)) {
            says(SampleState.copy(downloads = downloads))
            meanwhile()
            assertFalse(box().there())
        }
        assertEquals("asked", emptyList<String>(), asked.filter { it != "waitNews" })
    }

    private val shade get() = shadowOf(app.getSystemService(NotificationManager::class.java))
    private fun notice() = shade.getNotification(Notices.DOWNLOADS_ID)
    private fun finished(mark: Long, count: Int) {
        news += """{"ok":{"ring":null,"paused":null,"downloads":{"mark":$mark,"count":$count}}}"""
    }

    @Test
    fun there_is_a_notice_only_while_the_page_is_not_on_the_screen_and_a_tap_opens_it() {
        shade.setNotificationsEnabled(true)
        says(SampleState.copy(downloads = true))
        engine.serviceStarted()
        finished(1, 0)
        finished(2, 1)
        until("the notice") { notice() != null }
        val tapped = shadowOf(notice()!!.contentIntent).savedIntent

        val main = open(tapped)
        says(SampleState.copy(downloads = true))
        until("the page") { compose.onNodeWithText("Nothing downloaded yet").there() }
        until("the notice goes") { notice() == null }
        // Seen on the page itself.
        val before = asked.count { it == "waitNews" }
        finished(3, 1)
        until("told") { asked.count { it == "waitNews" } > before }
        meanwhile()
        assertEquals(null, notice())

        // On Home it is told of again, and the tap brings the page back in the app that is open.
        compose.onNodeWithContentDescription("Back").performClick()
        idle()
        assertFalse(compose.onNodeWithText("Nothing downloaded yet").there())
        finished(4, 2)
        until("the notice again") { notice() != null }
        main.newIntent(tapped)
        until("the page again") { compose.onNodeWithText("Nothing downloaded yet").there() }
        compose.onNodeWithText("Home").assertIsSelected()
        // The app is left with the page open: then nobody sees it.
        main.pause().stop()
        finished(5, 1)
        until("the notice in the back") { notice() != null }
    }

    @Test
    fun stopped_in_the_background_nothing_waits_or_tells_the_page_goes_on_and_turned_on_again_it_waits() {
        shade.setNotificationsEnabled(true)
        says(SampleState.copy(downloads = true))
        engine.serviceStarted()
        finished(1, 0)
        finished(2, 1)
        until("the notice") { notice() != null && asked.count { it == "waitNews" } == 3 }

        app.setStopped(true)
        // What Android does when the service is stopped.
        engine.serviceStopped()
        assertEquals("the notice goes too", null, notice())
        finished(3, 1)
        meanwhile()
        assertEquals("no wait", 3, asked.count { it == "waitNews" })
        assertEquals(null, notice())

        // The app itself goes on, the page too.
        open()
        says(SampleState.copy(downloads = true))
        compose.onNodeWithText(StopWords.NOW).assertExists()
        until("the card") { "downloadsCard" in asked }
        box().performScrollTo().performClick()
        until("the page") { compose.onNodeWithText("Nothing downloaded yet").there() }
        assertTrue("downloadsWait" in asked)
        meanwhile()
        assertEquals("still no wait", 3, asked.count { it == "waitNews" })
        compose.onNodeWithContentDescription("Back").performClick()
        idle()

        news.clear()
        app.setStopped(false)
        engine.serviceStarted()
        until("it waits again") { asked.count { it == "waitNews" } == 4 }
        assertEquals("what finished meanwhile is not told", 0L, marks.last())
        finished(9, 0)
        finished(10, 2)
        until("the notice again") { notice() != null }
    }

    /** From the list of recent apps the old intent comes back: nobody has tapped the notice now. */
    @Test
    fun opened_from_the_recent_apps_it_is_home() {
        open(Intent(Notices.ACTION_DOWNLOADS).addFlags(Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY))
        says(SampleState.copy(downloads = true))
        meanwhile()
        compose.onNodeWithText("Power").assertExists()
        assertEquals(0, asked.count { it == "downloadsWait" })
    }
}
