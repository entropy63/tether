package app.tether.phone

import android.app.Application
import android.content.ClipData
import android.content.ClipboardManager
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Intent
import android.database.Cursor
import android.database.MatrixCursor
import android.graphics.Bitmap
import android.net.Uri
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.os.PersistableBundle
import android.os.PowerManager
import android.provider.MediaStore
import android.provider.OpenableColumns
import app.tether.phone.clip.SAMSUNG_FILES
import app.tether.phone.clip.ClipContent
import app.tether.phone.clip.ClipKind
import app.tether.phone.clip.ClipStore
import app.tether.phone.clip.ClipTab
import app.tether.phone.clip.Opening
import app.tether.phone.clip.ClipboardEngine
import app.tether.phone.clip.OWN_MARKER
import app.tether.phone.clip.RealClipNative
import app.tether.phone.clip.SENSITIVE_MARKER
import app.tether.phone.clip.KeptClips
import app.tether.phone.clip.SyncStatus
import app.tether.phone.data.PcStore
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.NativeLink
import app.tether.phone.link.Network
import app.tether.phone.ui.StopWords
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeNotNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowToast
import java.io.File

/** Another app's content: the files put into [files], by the last part of their address. */
class FakeProvider : ContentProvider() {
    class Entry(val type: String, val name: String, val file: File)

    val files = mutableMapOf<String, Entry>()

    override fun onCreate() = true

    companion object {
        /** As if the phone had no room for another file in Downloads. */
        @Volatile var full = false
    }
    private fun entry(uri: Uri) = files.getValue(uri.lastPathSegment!!)
    override fun getType(uri: Uri) = files[uri.lastPathSegment]?.type

    override fun query(uri: Uri, projection: Array<String>?, s: String?, a: Array<String>?, o: String?): Cursor =
        MatrixCursor(arrayOf(projection?.first() ?: OpenableColumns.DISPLAY_NAME)).apply {
            if (projection?.first() == OpenableColumns.DISPLAY_NAME) addRow(arrayOf(entry(uri).name))
        }

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor =
        ParcelFileDescriptor.open(entry(uri).file, ParcelFileDescriptor.parseMode(mode))

    override fun insert(uri: Uri, values: ContentValues?): Uri {
        check(!full) { "no room left" }
        val key = "${files.size}"
        val name = values!!.getAsString(MediaStore.MediaColumns.DISPLAY_NAME)
        val folder = values.getAsString(MediaStore.MediaColumns.RELATIVE_PATH)
        val file = File(context!!.cacheDir, "media/$folder/$name").apply {
            parentFile!!.mkdirs()
            createNewFile()
        }
        files[key] = Entry(values.getAsString(MediaStore.MediaColumns.MIME_TYPE), name, file)
        return Uri.withAppendedPath(uri, key)
    }

    override fun update(uri: Uri, values: ContentValues?, s: String?, a: Array<String>?) = 1
    override fun delete(uri: Uri, s: String?, a: Array<String>?) = 1
}

/**
 * The engine on the real core, built for this machine; the second test talks to a
 * pretend PC over loopback. Runs only with `-PhostNativeTest=true`.
 */
@RunWith(RobolectricTestRunner::class)
class ClipNativeTest {
    @get:Rule val folder = TemporaryFolder()

    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private val clipboard get() = app.getSystemService(ClipboardManager::class.java)
    private lateinit var other: FakeProvider
    private var wifiUp = true

    @Before
    fun providers() {
        assumeNotNull(System.getProperty("tether.fakeSyncPc"))
        other = Robolectric.buildContentProvider(FakeProvider::class.java).create("test.files").get()
    }

    private fun engine(pcs: PcStore) = ClipboardEngine(
        app,
        box = FlipBox(),
        pcs = pcs,
        network = object : Network {
            override fun useWifi() = wifiUp
            override fun watch(onChange: () -> Unit) {}
            override fun stopWatching() {}
        },
    )

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 30_000
        while (true) {
            shadowOf(Looper.getMainLooper()).idle()
            if (met()) return
            check(System.currentTimeMillis() < end) { "not reached: $what" }
            Thread.sleep(20)
        }
    }

    private fun ClipboardEngine.history() = runBlocking { list(ClipTab.History, "", 50).items }

    private fun content(name: String, type: String, bytes: ByteArray): Uri {
        val file = folder.newFile().apply { writeBytes(bytes) }
        val key = "${other.files.size}"
        other.files[key] = FakeProvider.Entry(type, name, file)
        return Uri.parse("content://test.files/$key")
    }

    private fun picture(): ByteArray = java.io.ByteArrayOutputStream().also {
        Bitmap.createBitmap(300, 100, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.PNG, 100, it)
    }.toByteArray()

    private fun clipText() = clipboard.primaryClip?.getItemAt(0)?.text?.toString()

    /** The made-up history that 0.14 left, with the key it was made with. */
    @Test
    fun the_history_from_before_the_update_is_put_back() {
        val home = folder.newFolder("clip")
        File("../../crates/tether-clip/tests/history-0.14").copyRecursively(File(home, "history"))
        val box = FlipBox()
        File(home, "key").writeBytes(box.seal(ByteArray(32) { 7 }))
        val store = ClipStore(home, box, RealClipNative) { true }
        assertTrue(store.ensureOpen())
        assertNotNull(store.kept().before)
        assertNull(store.kept().after)
        // Only Saved: what is old in History is cleaned when it is opened.
        fun saved() = store.list(ClipTab.Saved, "", 50).items
        assertEquals(listOf("copied and saved"), saved().map { it.preview })
        assertTrue(store.remove(saved().single().id, ClipTab.Saved))
        assertEquals(0, saved().size)
        assertTrue(store.goBack())
        assertEquals(listOf("copied and saved"), saved().map { it.preview })
        // What was put back was copied as well.
        assertNotNull(store.kept().before)
        assertTrue(store.deleteKept(after = false))
        assertNull(store.kept().before)
        assertFalse("there is no way back any more", store.goBack())
        // So is what was there until then, until it is deleted too.
        assertNotNull(store.kept().after)
        assertTrue(store.deleteKept(after = true))
        assertEquals(KeptClips(), store.kept())
        assertEquals(listOf("history"), home.list().orEmpty().filter { it.startsWith("history") })
        assertEquals(1, saved().size)
        // The bridge has one history for the whole process: the next test opens its own.
    }

    @Test
    fun captures_stores_and_copies_through_the_real_core() {
        val engine = engine(PcStore(folder.newFolder("pc"), FlipBox()))
        shadowOf(Looper.getMainLooper()).idle()

        // A copy in another app, seen while ours has the focus.
        clipboard.setPrimaryClip(ClipData.newPlainText("", "hello"))
        until("text kept") { engine.history().size == 1 }
        clipboard.setPrimaryClip(
            ClipData.newPlainText("", "sample password").apply {
                description.extras = PersistableBundle().apply { putBoolean(SENSITIVE_MARKER, true) }
            },
        )
        until("password kept") { engine.history().size == 2 }
        val secret = engine.history().first()
        assertTrue(secret.private)
        assertEquals("", secret.preview)
        assertEquals(ClipContent.Text("sample password"), runBlocking { engine.content(secret.id) })

        // What Tether puts there itself is not taken again.
        assertTrue(runBlocking { engine.copy(engine.history().map { it.id }.reversed()) })
        assertEquals("hello\nsample password", clipText())
        val extras = clipboard.primaryClip!!.description.extras!!
        assertTrue(extras.getBoolean(OWN_MARKER) && extras.getBoolean(SENSITIVE_MARKER))
        shadowOf(Looper.getMainLooper()).idle()
        Thread.sleep(200)
        assertEquals(2, engine.history().size)

        // A picture.
        clipboard.setPrimaryClip(ClipData.newUri(app.contentResolver, "", content("shot.png", "image/png", picture())))
        until("picture kept") { engine.history().size == 3 }
        val image = engine.history().first()
        assertEquals(ClipKind.Photo, image.kind)
        assertEquals(300 to 100, image.width to image.height)
        assertNotNull(runBlocking { engine.thumb(image.id) })
        assertTrue(runBlocking { engine.image(image.id) }!!.isNotEmpty())
        assertTrue(runBlocking { engine.copy(listOf(image.id)) })
        assertEquals("app.tether.phone.clipshare", clipboard.primaryClip!!.getItemAt(0).uri.authority)

        // Shared files: copied into the app's own storage, under safe names.
        var released = false
        val share = Intent(Intent.ACTION_SEND)
            .putExtra(Intent.EXTRA_STREAM, content("../../evil.txt", "text/plain", "data".toByteArray()))
        assertTrue(engine.share(share) { released = true })
        until("file kept") { engine.history().size == 4 && released }
        val file = engine.history().first()
        assertEquals("evil.txt", file.preview)
        assertEquals(4L, file.fileBytes)
        val path = (runBlocking { engine.content(file.id) } as ClipContent.Files).paths.single()
        assertTrue(path.startsWith(File(app.noBackupFilesDir, "clip/files").path))
        assertEquals("data", File(path).readText())
        assertFalse(engine.share(Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, Uri.fromFile(File(path)))) {})

        // Saved, and gone.
        val hello = engine.history().first { it.preview == "hello" }
        runBlocking {
            engine.pin(hello.id)
            engine.addSaved("Address", "1 Sample Street")
            assertEquals(2, engine.list(ClipTab.Saved, "", 10).total)
            assertEquals(1, engine.list(ClipTab.Saved, "addr", 10).total)
            engine.remove(file.id, ClipTab.History)
        }
        assertEquals(3, engine.history().size)
        assertNull(runBlocking { engine.content(file.id) })

        // Shared while Tether is stopped in the background: kept, said so, and nothing is started for it.
        app.setStopped(true)
        shadowOf(app as Application).clearStartedServices()
        assertTrue(engine.share(Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_TEXT, "for later")) {})
        until("kept while stopped") { ShadowToast.getTextOfLatestToast() == StopWords.KEPT }
        assertEquals("for later", engine.history().first().preview)
        assertNull(shadowOf(app as Application).nextStartedService)

        // Nothing of it is readable on disk.
        val onDisk = File(app.noBackupFilesDir, "clip/history").walk().filter { it.isFile }
        assertFalse(onDisk.any { "sample password" in it.readBytes().decodeToString() })
    }

    @Test
    fun syncs_with_a_pretend_pc() {
        Robolectric.buildContentProvider(FakeProvider::class.java).create(MediaStore.AUTHORITY)
        val pcFolder = folder.newFolder("fake")
        val fake = ProcessBuilder(System.getProperty("tether.fakeSyncPc"), pcFolder.path).inheritIO().start()
        var engine: ClipboardEngine? = null
        try {
            val qr = File(pcFolder, "qr.txt")
            until("the pretend PC started") { qr.length() > 0 }
            val pcs = PcStore(folder.newFolder("phone"), FlipBox())
            val link = NativeLink()
            val identity = link.newIdentity()
            val paired = Answers.record(link.pair(identity, qr.readText(), "Test phone")) as Answer.Ok
            pcs.saveIdentity(identity)
            pcs.savePaired(paired.value)

            val sync = engine(pcs).also { engine = it }
            sync.serviceStarted()
            until("synced") { sync.status.value == SyncStatus.Synced }

            fun tell(name: String, text: String) {
                val part = File(pcFolder, "$name.part").apply { writeText(text) }
                part.renameTo(File(pcFolder, name))
            }
            fun onPc(): List<JSONObject> {
                val rows = runCatching { JSONArray(File(pcFolder, "history.json").readText()) }.getOrNull()
                return List(rows?.length() ?: 0) { rows!!.getJSONObject(it) }
            }

            clipboard.setPrimaryClip(ClipData.newPlainText("", "from the phone"))
            until("on the PC") { onPc().any { it.getString("preview") == "from the phone" } }

            tell("copy.txt", "from the PC")
            until("on the phone's clipboard") { clipText() == "from the PC" }
            assertTrue(clipboard.primaryClip!!.description.extras!!.getBoolean(OWN_MARKER))
            assertEquals(2, sync.history().size)

            // A file shared on the phone, asked for on the PC.
            sync.share(
                Intent(Intent.ACTION_SEND)
                    .putExtra(Intent.EXTRA_STREAM, content("up.bin", "application/zip", ByteArray(100_000) { 7 })),
            ) {}
            until("offered to the PC") { onPc().any { it.getString("preview") == "up.bin" } }
            val offered = onPc().first { it.getString("preview") == "up.bin" }
            assertTrue(offered.getBoolean("away"))
            tell("want.txt", offered.getString("id"))
            until("sent to the PC") { File(pcFolder, "in/up.bin").length() == 100_000L }
            fun asked() = File(pcFolder, "input.log").takeIf(File::exists)?.readText().orEmpty()
            assertTrue("on a connection of its own", "files up" in asked())

            // A file copied on the PC, fetched with Transfer.
            val source = folder.newFile("down.bin").apply { writeBytes(ByteArray(200_000) { 3 }) }
            tell("copy-file.txt", source.path)
            until("shown on the phone") { sync.history().any { it.preview == "down.bin" && it.away } }
            val away = sync.history().first { it.preview == "down.bin" }
            sync.transfer(away.id)
            until("downloaded") {
                sync.history().any { it.id == away.id && !it.away } && sync.transfers.value.isEmpty()
            }
            assertTrue("files down" in asked())
            val arrived = File(app.cacheDir, "media/Download/Tether/down.bin")
            assertEquals(200_000L, arrived.length())
            assertFalse(File(app.noBackupFilesDir, "clip/incoming/down.bin").exists())
            assertTrue(runBlocking { sync.copy(listOf(away.id)) })
            assertEquals(MediaStore.AUTHORITY, clipboard.primaryClip!!.getItemAt(0).uri.authority)

            // A tap: the phone's app for it gets a content address it may read once.
            val application = shadowOf(app as Application)
            application.clearNextStartedActivities()
            assertEquals(Opening.Opened, runBlocking { sync.open(away.id) })
            val opened = application.nextStartedActivity
            assertEquals(Intent.ACTION_VIEW, opened.action)
            assertEquals(MediaStore.AUTHORITY, opened.data!!.authority)
            assertTrue(opened.flags and Intent.FLAG_GRANT_READ_URI_PERMISSION != 0)

            // Nothing on the phone takes it: that is said, and nothing is started.
            application.checkActivities(true)
            assertEquals(Opening.NoApp, runBlocking { sync.open(away.id) })
            assertEquals(Opening.Failed, runBlocking { sync.open(away.id, folder = true) })
            application.checkActivities(false)
            assertEquals(Opening.Folder, runBlocking { sync.open(away.id, folder = true) })
            // Where every app answers, the first one asked is Samsung's.
            assertEquals(SAMSUNG_FILES, application.nextStartedActivity.`package`)

            // Deleted since: said so, and fetched again under the same row.
            assertTrue(arrived.delete())
            assertEquals(Opening.Missing, runBlocking { sync.open(away.id) })
            assertFalse(runBlocking { sync.copy(listOf(away.id)) })
            sync.transfer(away.id)
            until("fetched again") { arrived.length() == 200_000L && sync.transfers.value.isEmpty() }
            assertEquals(Opening.Opened, runBlocking { sync.open(away.id) })
            assertEquals(1, sync.history().count { it.preview == "down.bin" })

            // An app file goes to the folder, from where Android lets it be installed.
            val package_ = folder.newFile("some.apk").apply { writeBytes(ByteArray(10_000) { 9 }) }
            tell("copy-file.txt", package_.path)
            until("shown on the phone") { sync.history().any { it.preview == "some.apk" && it.away } }
            val apk = sync.history().first { it.preview == "some.apk" }
            sync.transfer(apk.id)
            until("downloaded") {
                sync.history().any { it.id == apk.id && !it.away } && sync.transfers.value.isEmpty()
            }
            application.clearNextStartedActivities()
            assertEquals(Opening.Installer, runBlocking { sync.open(apk.id) })
            assertNull(application.nextStartedActivity)

            // No room in Downloads: the file stays in the app, and moves at the next start.
            FakeProvider.full = true
            val second = folder.newFile("late.bin").apply { writeBytes(ByteArray(50_000) { 5 }) }
            tell("copy-file.txt", second.path)
            until("shown on the phone") { sync.history().any { it.preview == "late.bin" && it.away } }
            val stuck = sync.history().first { it.preview == "late.bin" }
            sync.transfer(stuck.id)
            until("the move failed") { sync.transfers.value[stuck.id]?.failed == true }
            FakeProvider.full = false
            sync.serviceStopped()
            // Hanging up ends a waiting read at once on Android. Windows does not wake one (see
            // tether-link's tests), so there the two that wait for the PC are left out.
            val waits = if (File.separatorChar == '\\') setOf("tether-clip-wait", "tether-ring-wait") else emptySet()
            fun threads() = Thread.getAllStackTraces().keys
                .filter { it.isAlive && it.name.startsWith("tether-") && it.name !in waits }.toSet()
            val before = threads()
            val restarted = engine(pcs).also { engine = it }
            restarted.serviceStarted()
            val moved = File(app.cacheDir, "media/Download/Tether/late.bin")
            until("moved after the restart") { moved.length() == 50_000L }
            until("synced again") { restarted.status.value == SyncStatus.Synced }

            // The screen goes off and on again.
            val power = shadowOf(app.getSystemService(PowerManager::class.java))
            power.turnScreenOn(false)
            app.sendBroadcast(Intent(Intent.ACTION_SCREEN_OFF))
            until("waiting") { restarted.status.value == SyncStatus.Waiting }
            power.turnScreenOn(true)
            app.sendBroadcast(Intent(Intent.ACTION_SCREEN_ON))
            until("synced again") { restarted.status.value == SyncStatus.Synced }

            // Stopped, nothing of it goes on, and it comes back.
            assertTrue((threads() - before).isNotEmpty())
            restarted.serviceStopped()
            val end = System.currentTimeMillis() + 8_000
            while ((threads() - before).isNotEmpty()) {
                check(System.currentTimeMillis() < end) { "still there: ${(threads() - before).map { it.name }}" }
                Thread.sleep(20)
            }
            restarted.serviceStarted()
            until("synced after that") { restarted.status.value == SyncStatus.Synced }

            tell("off", "off")
            until("off on the PC") {
                restarted.appShown()
                Thread.sleep(200)
                restarted.status.value == SyncStatus.OffOnPc
            }
        } finally {
            engine?.serviceStopped()
            fake.destroy()
        }
    }
}
