package app.tether.phone

import android.app.NotificationManager
import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Color
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSession
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.os.Looper
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import app.tether.phone.data.Settings
import app.tether.phone.data.ThemeChoice
import app.tether.phone.find.RingTarget
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.Link
import app.tether.phone.link.LinkCode
import app.tether.phone.link.Opened
import app.tether.phone.link.Phase
import app.tether.phone.link.Song
import app.tether.phone.link.coverOf
import app.tether.phone.sound.AndroidSongDevice
import app.tether.phone.sound.LinkSoundPort
import app.tether.phone.sound.MediaAction
import app.tether.phone.sound.PhoneMedia
import app.tether.phone.sound.SongDevice
import app.tether.phone.sound.SongListener
import app.tether.phone.sound.SoundLoop
import app.tether.phone.sound.SoundPort
import app.tether.phone.sound.isNews
import app.tether.phone.sound.jpegOf
import app.tether.phone.sound.moved
import app.tether.phone.sound.pictureId
import app.tether.phone.ui.settings.SettingsActions
import app.tether.phone.ui.settings.SettingsScreen
import app.tether.phone.ui.settings.SettingsUi
import app.tether.phone.ui.theme.TetherTheme
import app.tether.phone.widget.WidgetButtons
import java.lang.reflect.Proxy
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.random.Random
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.GraphicsMode

private class FakeSongs : SongDevice {
    @Volatile var now: Song? = null
    @Volatile var jpeg: ByteArray? = null
    @Volatile var owner: Any? = null
    @Volatile var changed: (() -> Unit)? = null
    override fun read() = now
    override fun picture() = jpeg
    override fun watch(owner: Any, changed: () -> Unit) {
        this.owner = owner
        this.changed = changed
    }
    override fun stopWatching(owner: Any) {
        if (this.owner === owner) this.owner = null
    }
}

private class SongPc : SoundPort {
    @Volatile var takes = true
    val reports = CopyOnWriteArrayList<PhoneMedia>()
    val pictures = CopyOnWriteArrayList<ByteArray>()
    val answers = LinkedBlockingQueue<Answer<List<MediaAction>>>()
    @Volatile var waits = 0
    override fun open(identity: ByteArray, record: String): Answer<Opened> = Answer.Ok(Opened(1, "pc"))
    override fun supported(handle: Long): Answer<Boolean> = Answer.Ok(takes)
    override fun report(handle: Long, media: PhoneMedia): Answer<Unit> = Answer.Ok(Unit).also { reports += media }
    override fun wait(handle: Long, secs: Int): Answer<List<MediaAction>> {
        waits++
        return answers.poll(20, TimeUnit.SECONDS) ?: Answer.Error(LinkCode.Unreachable)
    }
    override fun picture(handle: Long, jpeg: ByteArray): Answer<Unit> = Answer.Ok(Unit).also { pictures += jpeg }
    override fun close(handle: Long) {}
    override fun cut(handle: Long) {
        answers += Answer.Error(LinkCode.Unreachable)
    }
}

/** The phone's own song on its way to the PC. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class PhoneSongTest {
    @get:Rule val compose = createComposeRule()

    private val app: Context = RuntimeEnvironment.getApplication()
    private val pc = SongPc()
    private val sound = FakeSound()
    private val songs = FakeSongs()
    private val loop = SoundLoop(
        pc, sound, { RingTarget(ByteArray(1), "pc") }, { "one" }, { true },
        pauses = longArrayOf(20, 60_000), soonMs = 5, joinMs = 10, settleMs = 30, songs = songs,
    )

    @After
    fun stop() = loop.stop()

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 10_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what" }
            Thread.sleep(5)
        }
    }

    @Test
    fun a_song_is_told_once_and_again_only_when_it_changes() {
        songs.now = Ferry
        loop.start()
        until("waiting") { pc.waits == 1 }
        assertEquals(Ferry, pc.reports.single().song)
        songs.changed!!()
        Thread.sleep(150)
        assertEquals("time going by is no news", 1, pc.reports.size)
        songs.now = Ferry.copy(playing = false)
        songs.changed!!()
        until("paused") { pc.reports.size == 2 }
        // Switched off, or no longer allowed by Android: the PC forgets it.
        songs.now = null
        loop.songChanged()
        until("forgotten") { pc.reports.size == 3 }
        assertNull(pc.reports[2].song)
        assertTrue("never by itself", pc.pictures.isEmpty())
    }

    @Test
    fun the_picture_goes_only_when_the_pc_asks() {
        songs.now = Ferry
        songs.jpeg = byteArrayOf(1, 2, 3)
        loop.start()
        until("waiting") { pc.waits == 1 }
        pc.answers += Answer.Ok(listOf(MediaAction.SongPicture))
        until("sent") { pc.pictures.size == 1 }
        assertArrayEquals(byteArrayOf(1, 2, 3), pc.pictures[0])
        assertTrue("no key is pressed for it", sound.applied.isEmpty())
        assertEquals(1, pc.reports.size)
        assertEquals(Answer.Ok(listOf(MediaAction.SongPicture)), Answers.media("""{"ok":[{"do":"song_picture"}]}"""))
    }

    @Test
    fun nothing_is_listened_to_without_a_pc_that_takes_it() {
        pc.takes = false
        songs.now = Ferry
        loop.start()
        Thread.sleep(100)
        assertNull(songs.changed)
        assertTrue(pc.reports.isEmpty())
        loop.stop()
        pc.takes = true
        loop.start()
        until("waiting") { pc.waits == 1 }
        assertNotNull(songs.owner)
        loop.stop()
        until("let go") { songs.owner == null }
    }

    @Test
    fun the_report_an_older_pc_gets_only_has_one_field_more() {
        val said = CopyOnWriteArrayList<String>()
        val none = Proxy.newProxyInstance(Link::class.java.classLoader, arrayOf(Link::class.java)) { _, _, _ -> null } as Link
        val link = object : Link by none {
            override fun mediaReport(handle: Long, media: String) = """{"ok":null}""".also { said += media }
        }
        val port = LinkSoundPort(link)
        port.report(1, PhoneMedia(40, muted = false, playing = true))
        port.report(1, PhoneMedia(40, muted = false, playing = true, song = Ferry.copy(lengthMs = null)))
        assertEquals("""{"volume":40,"muted":false,"playing":true}""", said[0])
        assertEquals(
            """{"volume":40,"muted":false,"playing":true,"song":{"title":"Evening Ferry","artist":"The Paper Boats",""" +
                """"app":"Music","playing":true,"position_ms":84000,"speed":100,"next":true,"previous":true,"picture":"ferry"}}""",
            said[1],
        )
        assertTrue(PhoneMedia(40, false, true, song = Ferry).toString().none { it == 'F' })
    }

    @Test
    fun a_jump_is_news_and_time_is_not() {
        assertFalse(isNews(null, 0, null))
        assertTrue(isNews(null, 0, Ferry) && isNews(Ferry, 0, null))
        assertFalse(isNews(Ferry, 30_000, Ferry.copy(positionMs = 114_500)))
        assertTrue(isNews(Ferry, 30_000, Ferry))
        assertTrue(isNews(Ferry, 0, Ferry.copy(title = "Clay Hills")))
        fun state(at: Long, updated: Long, what: Int = PlaybackState.STATE_PLAYING) =
            PlaybackState.Builder().setState(what, at, 1f, updated).build()
        assertFalse(moved(state(1_000, 50_000), state(2_000, 51_000)))
        assertTrue(moved(state(1_000, 50_000), state(9_000, 51_000)))
        assertTrue(moved(state(1_000, 50_000), state(2_000, 51_000, PlaybackState.STATE_PAUSED)))
    }

    private val name = SongListener.name(app)
    private fun allow(on: Boolean) =
        shadowOf(app.getSystemService(NotificationManager::class.java)).setNotificationListenerAccessGranted(name, on)

    private fun player(title: String?, playing: Boolean, art: Bitmap? = null): MediaController {
        val controller = MediaController(app, MediaSession(app, title ?: "none").sessionToken)
        val state = if (playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED
        shadowOf(controller).setPackageName("other.app")
        shadowOf(controller).setPlaybackState(
            PlaybackState.Builder().setState(state, 84_000, 1f, SystemClock.elapsedRealtime())
                .setActions(PlaybackState.ACTION_SKIP_TO_NEXT).build(),
        )
        val metadata = MediaMetadata.Builder()
        title?.let { metadata.putText(MediaMetadata.METADATA_KEY_TITLE, it) }
        art?.let { metadata.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, it) }
        metadata.putLong(MediaMetadata.METADATA_KEY_DURATION, 228_000)
        shadowOf(controller).setMetadata(metadata.build())
        return controller
    }

    @Test
    fun without_the_switch_or_androids_permission_nothing_is_read() {
        val players = shadowOf(app.getSystemService(MediaSessionManager::class.java))
        players.addController(player("Evening Ferry", playing = true))
        var wanted = false
        val device = AndroidSongDevice(app) { wanted }
        allow(true)
        assertNull(device.read())
        wanted = true
        assertEquals("Evening Ferry", device.read()?.title)
        allow(false)
        assertNull(device.read())
        assertNull(device.picture())
    }

    @Test
    fun the_player_that_plays_is_told_with_a_small_picture() {
        allow(true)
        val players = shadowOf(app.getSystemService(MediaSessionManager::class.java))
        players.addController(player("Paused", playing = false))
        val large = Bitmap.createBitmap(2000, 1000, Bitmap.Config.ARGB_8888).also { it.eraseColor(Color.BLUE) }
        players.addController(player("Evening Ferry", playing = true, art = large))
        val device = AndroidSongDevice(app) { true }
        val song = device.read()!!
        assertEquals("Evening Ferry", song.title)
        assertEquals(listOf<Any?>(true, 228_000L, 100, true, false), listOf(song.playing, song.lengthMs, song.speed, song.next, song.previous))
        assertTrue(song.positionMs!! in 84_000..90_000)
        val jpeg = device.picture()!!
        assertEquals(pictureId(jpeg), song.picture)
        coverOf(jpeg)!!.let { assertEquals(640 to 320, it.width to it.height) }
    }

    @Test
    fun it_hears_of_a_new_player_until_it_stops() {
        allow(true)
        val players = shadowOf(app.getSystemService(MediaSessionManager::class.java))
        val device = AndroidSongDevice(app) { true }
        var heard = 0
        val (one, two) = Any() to Any()
        device.watch(one) { heard++ }
        players.addController(player("Evening Ferry", playing = true))
        shadowOf(Looper.getMainLooper()).idle()
        assertTrue(heard > 0)
        device.watch(two) { heard = 100 }
        // The one before cannot end what is the other's.
        device.stopWatching(one)
        players.addController(player("Clay Hills", playing = true))
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals(100, heard)
        heard = 0
        device.stopWatching(two)
        players.addController(player("Night Radio", playing = true))
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals(0, heard)
    }

    @Test
    fun a_picture_is_never_larger_than_agreed() {
        val dots = Random(4)
        val noise = Bitmap.createBitmap(IntArray(900 * 900) { dots.nextInt() or (255 shl 24) }, 900, 900, Bitmap.Config.ARGB_8888)
        jpegOf(noise)?.let { assertTrue(it.size <= 100_000) }
        val ferry = javaClass.classLoader!!.getResourceAsStream("song/ferry.jpg")!!.readBytes()
        // As the PC names it.
        assertEquals("6e5bab9c5fcb8df9", pictureId(ferry))
    }

    /** It cannot be handed a notification, and there is nothing in it that would take one. */
    @Test
    fun the_service_takes_no_notification() {
        val info = app.packageManager.getServiceInfo(
            ComponentName(app, SongListener::class.java), PackageManager.ComponentInfoFlags.of(PackageManager.GET_META_DATA.toLong()),
        )
        assertFalse(info.exported)
        assertEquals("android.permission.BIND_NOTIFICATION_LISTENER_SERVICE", info.permission)
        assertEquals("", info.metaData.getString("android.service.notification.default_filter_types"))
        assertEquals(
            setOf("conversations", "alerting", "ongoing", "silent"),
            info.metaData.getString("android.service.notification.disabled_filter_types")!!.split('|').toSet(),
        )
        val methods = SongListener::class.java.declaredMethods.map { it.name }
        assertTrue("$methods", methods.none { "Notification" in it || "Ranking" in it })
    }

    @Test
    fun it_is_off_until_the_person_asks_for_it() {
        assertFalse(Settings(app).prefs.value.pcSong)
        Settings(app).setPcSong(true)
        assertTrue(Settings(app).prefs.value.pcSong)
    }

    @Test
    fun the_row_is_on_only_when_android_allows_it_too() {
        val asked = mutableListOf<Boolean>()
        var ui by mutableStateOf(songSettings(wanted = false, allowed = false))
        compose.setContent { TetherTheme(dark = true) { SettingsScreen(ui, SettingsActions(pcSong = { asked += it })) } }
        fun row() = compose.onNodeWithText("Show the song on your PC", substring = true).performScrollTo()
        val help = compose.onNodeWithText("Restricted setting", substring = true)
        row().assertIsOff().performClick()
        help.assertDoesNotExist()
        // Android's page was left without a yes.
        ui = songSettings(wanted = true, allowed = false)
        row().assertIsOff().performClick()
        help.assertExists()
        ui = songSettings(wanted = true, allowed = true)
        row().assertIsOn().performClick()
        help.assertDoesNotExist()
        assertEquals(listOf(true, true, false), asked)
        compose.onNodeWithText("reads no notifications", substring = true).assertExists()
    }
}

internal fun songSettings(wanted: Boolean, allowed: Boolean, sync: Boolean = true) = SettingsUi(
    theme = ThemeChoice.Dark, widgetButtons = WidgetButtons.DEFAULT, pcName = "My-PC", phase = Phase.Online,
    pairedAt = null, version = "0.1.0", localNetworkMissing = false, access = Allowed,
    sync = sync, pcSong = wanted, songAllowed = allowed,
)
