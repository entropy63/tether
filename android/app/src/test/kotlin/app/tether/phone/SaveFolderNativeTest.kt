package app.tether.phone

import android.app.Application
import android.content.Intent
import android.os.Looper
import android.provider.MediaStore
import app.tether.phone.clip.ClipTab
import app.tether.phone.clip.ClipboardEngine
import app.tether.phone.clip.Opening
import app.tether.phone.clip.SAMSUNG_FILES
import app.tether.phone.clip.STORAGE
import app.tether.phone.clip.SaveFolders
import app.tether.phone.clip.SaveIn
import app.tether.phone.clip.SyncStatus
import app.tether.phone.data.PcStore
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.NativeLink
import app.tether.phone.link.Network
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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

/**
 * Files from a pretend PC into the chosen folder, through the real core. Runs only with
 * `-PhostNativeTest=true`.
 */
@RunWith(RobolectricTestRunner::class)
class SaveFolderNativeTest {
    @get:Rule val folder = TemporaryFolder()

    private val app get() = RuntimeEnvironment.getApplication() as TetherApp

    @Before
    fun providers() {
        assumeNotNull(System.getProperty("tether.fakeSyncPc"))
        FakeProvider.full = false
        Robolectric.buildContentProvider(FakeProvider::class.java).create(MediaStore.AUTHORITY)
    }

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 30_000
        while (true) {
            shadowOf(Looper.getMainLooper()).idle()
            if (met()) return
            check(System.currentTimeMillis() < end) { "not reached: $what" }
            Thread.sleep(20)
        }
    }

    @Test
    fun files_go_where_the_person_chose_and_open_from_there_after_a_change() {
        val storage = folder.newFolder("storage")
        val music = File(storage, "Music/PC").apply { mkdirs() }
        val provider = FakeFolders.install("primary" to storage)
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
            val sync = ClipboardEngine(
                app, box = FlipBox(), pcs = pcs,
                network = object : Network {
                    override fun useWifi() = true
                    override fun watch(onChange: () -> Unit) {}
                    override fun stopWatching() {}
                },
            ).also { engine = it }
            sync.serviceStarted()
            until("synced") { sync.status.value == SyncStatus.Synced }

            fun history() = runBlocking { sync.list(ClipTab.History, "", 50).items }
            fun row(name: String) = history().first { it.preview == name }
            fun send(name: String, bytes: Int) {
                val source = folder.newFile(name).apply { writeBytes(ByteArray(bytes) { 3 }) }
                File(pcFolder, "copy-file.part").apply { writeText(source.path) }.renameTo(File(pcFolder, "copy-file.txt"))
                until("$name shown") { history().any { it.preview == name && it.away } }
                sync.transfer(row(name).id)
                until("$name here") { !row(name).away && sync.transfers.value.isEmpty() }
            }
            fun open(name: String, folder: Boolean = false) = runBlocking { sync.open(row(name).id, folder) }

            val tree = FakeFolders.tree("primary:Music/PC")
            assertTrue(runBlocking { sync.saveIn(tree) })
            assertEquals(SaveIn.Folder(tree.toString(), "Music/PC"), app.settings.prefs.value.saveIn)
            assertTrue(runBlocking { sync.folderReachable() })
            send("song.bin", 200_000)
            assertEquals(200_000L, File(music, "song.bin").length())
            assertEquals("Music/PC", row("song.bin").folder)
            assertEquals(emptyList<File>(), File(app.noBackupFilesDir, "clip/incoming").walk().filter { it.isFile }.toList())

            // Opened the same way as one in Download/Tether, and its own folder is shown.
            val application = shadowOf(app as Application)
            application.clearNextStartedActivities()
            assertEquals(Opening.Opened, open("song.bin"))
            val opened = application.nextStartedActivity
            assertEquals(Intent.ACTION_VIEW, opened.action)
            assertEquals(STORAGE, opened.data!!.authority)
            assertTrue(opened.flags and Intent.FLAG_GRANT_READ_URI_PERMISSION != 0)
            assertEquals(Opening.Folder, open("song.bin", folder = true))
            val shown = application.nextStartedActivity
            assertEquals(SAMSUNG_FILES, shown.`package`)
            assertTrue(shown.getStringExtra("samsung.myfiles.intent.extra.START_PATH")!!.endsWith("/Music/PC"))

            // No room there: Download/Tether, and the person is told.
            provider.full = true
            send("big.bin", 90_000)
            until("said") { ShadowToast.getTextOfLatestToast() != null }
            assertEquals(
                "A file from your PC is in Download/Tether. It could not be saved in Music/PC",
                ShadowToast.getTextOfLatestToast(),
            )
            assertEquals("Download/Tether", row("big.bin").folder)
            assertEquals(90_000L, File(app.cacheDir, "media/Download/Tether/big.bin").length())
            assertEquals(listOf("song.bin"), music.list()!!.toList())
            provider.full = false

            // Another choice counts from now on; the earlier file still opens where it is.
            runBlocking { sync.saveIn(SaveIn.Download) }
            send("next.bin", 1_000)
            assertEquals(1_000L, File(app.cacheDir, "media/Download/next.bin").length())
            assertEquals("Download", row("next.bin").folder)
            assertEquals(Opening.Opened, open("song.bin"))
            assertEquals(listOf(tree), SaveFolders(app).held())

            // The folder's storage is out: that is not a deleted file.
            provider.volumes.clear()
            assertEquals(Opening.Unreachable, open("song.bin"))
            provider.volumes["primary"] = storage
            assertEquals(Opening.Opened, open("song.bin"))
            assertTrue(File(music, "song.bin").delete())
            assertEquals(Opening.Missing, open("song.bin"))

            // Fetched again, it goes where files go now. Its item deleted, nothing holds the old folder.
            sync.transfer(row("song.bin").id)
            until("fetched again") { File(app.cacheDir, "media/Download/song.bin").length() == 200_000L && sync.transfers.value.isEmpty() }
            assertEquals("Download", row("song.bin").folder)
            runBlocking { sync.remove(row("song.bin").id, ClipTab.History) }
            until("released") { SaveFolders(app).held().isEmpty() }
            assertFalse(history().any { it.preview == "song.bin" })
        } finally {
            engine?.serviceStopped()
            fake.destroy()
        }
    }
}
