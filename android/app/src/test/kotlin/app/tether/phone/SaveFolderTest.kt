package app.tether.phone

import android.app.Application
import android.content.Intent
import android.net.Uri
import android.provider.MediaStore
import androidx.core.net.toUri
import app.tether.phone.clip.Moved
import app.tether.phone.clip.PublicFiles
import app.tether.phone.clip.SAMSUNG_FILES
import app.tether.phone.clip.SaveFolders
import app.tether.phone.clip.SaveIn
import app.tether.phone.clip.Whereabouts
import app.tether.phone.clip.folderIntents
import app.tether.phone.data.Settings
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import java.io.File

/** Where the files that the PC sends are saved, on a pretend phone storage. */
@RunWith(RobolectricTestRunner::class)
class SaveFolderTest {
    @get:Rule val temporary = TemporaryFolder()

    private val app: Application get() = RuntimeEnvironment.getApplication()
    private lateinit var storage: File
    private lateinit var card: File
    private lateinit var provider: FakeFolders
    private lateinit var folders: SaveFolders
    private lateinit var public: PublicFiles
    private lateinit var remembered: File
    private lateinit var incoming: File

    @Before
    fun phone() {
        FakeProvider.full = false
        Robolectric.buildContentProvider(FakeProvider::class.java).create(MediaStore.AUTHORITY)
        storage = temporary.newFolder("storage")
        card = temporary.newFolder("card")
        provider = FakeFolders.install("primary" to storage, "12AB-34CD" to card)
        incoming = temporary.newFolder("incoming")
        remembered = File(temporary.root, "moved.json")
        folders = SaveFolders(app)
        public = PublicFiles(app, remembered, folders)
    }

    private fun made(path: String) = File(storage, path).apply { mkdirs() }

    private fun chosen(id: String, now: SaveIn = SaveIn.Tether) = folders.take(FakeFolders.tree(id), now)

    private fun arrived(item: String, name: String = "film.mkv", bytes: Int = 50_000) =
        File(incoming, "$item/$name").apply {
            parentFile!!.mkdirs()
            writeBytes(ByteArray(bytes) { (it + item.length).toByte() })
        }

    private fun download(path: String) = File(app.cacheDir, "media/$path")

    private fun held() = folders.held().map { it.toString() }

    // Settings.

    @Test
    fun at_first_it_is_download_tether_and_each_choice_is_kept() {
        assertEquals(SaveIn.Tether, Settings(app).prefs.value.saveIn)
        for (one in listOf(SaveIn.Download, SaveIn.Folder("content://a/tree/b", "Music/PC"), SaveIn.Tether)) {
            Settings(app).setSaveIn(one)
            assertEquals(one, Settings(app).prefs.value.saveIn)
        }
    }

    // The folder chooser's answer.

    @Test
    fun a_folder_from_the_chooser_is_kept_and_named_by_its_path() {
        made("Music/PC")
        File(card, "Films").mkdirs()
        val music = chosen("primary:Music/PC") as SaveIn.Folder
        assertEquals("Music/PC", music.name)
        assertEquals(listOf(music.tree), held())
        assertEquals("SD card/Films", chosen("12AB-34CD:Films")?.name)
    }

    @Test
    fun download_and_download_tether_need_no_permission_also_from_the_chooser() {
        made("Download/Tether")
        assertEquals(SaveIn.Tether, chosen("primary:Download/Tether"))
        assertEquals(SaveIn.Download, chosen("primary:Download"))
        assertEquals(emptyList<String>(), held())
    }

    @Test
    fun a_folder_nothing_can_be_saved_in_is_not_taken() {
        made("Music")
        provider.readOnly = true
        assertNull(chosen("primary:Music"))
        assertEquals(emptyList<String>(), held())
    }

    // Saving.

    @Test
    fun a_file_goes_into_the_chosen_folder_and_leaves_the_app() {
        val folder = made("Music/PC")
        val source = arrived("one")
        val bytes = source.readBytes()
        val saved = public.save(source, chosen("primary:Music/PC")!!)!!
        assertFalse(saved.instead)
        assertEquals("Music/PC", saved.moved.folder)
        assertTrue(bytes.contentEquals(File(folder, "film.mkv").readBytes()))
        assertFalse(source.exists())
        assertEquals(Whereabouts.Here, public.whereabouts(public.lookUp(source.path)!!))
        assertEquals(mapOf<String?, Set<String>>("one" to setOf("Music/PC")), public.places())
    }

    @Test
    fun download_itself_goes_through_the_phones_own_list() {
        assertEquals("Download", public.save(arrived("one"), SaveIn.Download)!!.moved.folder)
        assertEquals(50_000L, download("Download/film.mkv").length())
        assertEquals("Download/Tether", public.save(arrived("two"), SaveIn.Tether)!!.moved.folder)
        assertEquals(50_000L, download("Download/Tether/film.mkv").length())
    }

    @Test
    fun two_files_of_one_name_are_both_kept() {
        val folder = made("Music")
        val music = chosen("primary:Music")!!
        val (first, second) = arrived("one", bytes = 10) to arrived("second", bytes = 20)
        public.save(first, music)
        public.save(second, music)
        assertEquals(10L, File(folder, "film.mkv").length())
        assertEquals(20L, File(folder, "film (1).mkv").length())
        assertEquals("film (1).mkv", public.lookUp(second.path)!!.path.substringAfterLast('/'))
    }

    /** What the person sees when the folder does not take it: the file is in Download/Tether, and nothing is left over. */
    private fun saveInstead(where: SaveIn) {
        val source = arrived("one")
        val saved = public.save(source, where)!!
        assertTrue(saved.instead)
        assertEquals("Download/Tether", saved.moved.folder)
        assertEquals(50_000L, download("Download/Tether/film.mkv").length())
        assertFalse(source.exists())
        assertFalse(File(remembered.path + ".unfinished").exists())
    }

    @Test
    fun a_folder_that_was_deleted_loses_no_file() {
        val folder = made("Music")
        val music = chosen("primary:Music")!!
        assertTrue(folders.reachable(music))
        folder.delete()
        assertFalse(folders.reachable(music))
        saveInstead(music)
    }

    @Test
    fun a_permission_taken_back_loses_no_file() {
        val folder = made("Music")
        val music = chosen("primary:Music") as SaveIn.Folder
        FakeFolders.takeBack(music.tree.toUri())
        assertFalse(folders.reachable(music))
        saveInstead(music)
        assertEquals(0, folder.list()!!.size)
    }

    @Test
    fun a_card_that_is_out_loses_no_file() {
        File(card, "Films").mkdirs()
        val films = chosen("12AB-34CD:Films")!!
        provider.volumes -= "12AB-34CD"
        assertFalse(folders.reachable(films))
        saveInstead(films)
    }

    @Test
    fun with_no_room_there_no_half_file_stays() {
        val folder = made("Music")
        val music = chosen("primary:Music")!!
        provider.full = true
        saveInstead(music)
        assertEquals(0, folder.list()!!.size)
    }

    @Test
    fun a_file_that_came_out_too_short_does_not_count() {
        val folder = made("Music")
        val music = chosen("primary:Music")!!
        provider.short = true
        saveInstead(music)
        assertEquals(0, folder.list()!!.size)
    }

    @Test
    fun with_no_room_anywhere_the_file_stays_with_the_app() {
        val folder = made("Music")
        val music = chosen("primary:Music")!!
        provider.full = true
        FakeProvider.full = true
        val source = arrived("one")
        assertNull(public.save(source, music))
        assertEquals(50_000L, source.length())
        assertEquals(0, folder.list()!!.size)
        provider.full = false
        assertNotNull(public.save(source, music))
    }

    @Test
    fun what_cannot_be_written_down_stays_with_the_app() {
        val folder = made("Music")
        val music = chosen("primary:Music")!!
        // Something in the way of the list.
        remembered.mkdirs()
        File(remembered, "x").createNewFile()
        val source = arrived("one")
        assertNull(public.save(source, music))
        assertEquals(50_000L, source.length())
        assertEquals(0, folder.list()!!.size)
        assertNull(public.save(source, SaveIn.Tether))
        assertEquals(50_000L, source.length())
    }

    @Test
    fun a_half_file_from_before_the_app_was_closed_is_deleted_and_a_whole_one_is_not() {
        val folder = made("Music")
        val music = chosen("primary:Music") as SaveIn.Folder
        val whole = public.save(arrived("one"), music)!!.moved
        File(folder, "half.zip").writeText("ha")
        val half = whole.uri.replace("film.mkv", "half.zip")
        File(remembered.path + ".unfinished").writeText("${whole.uri}\n$half\n")
        PublicFiles(app, remembered).dropUnfinished()
        assertEquals(listOf("film.mkv"), folder.list()!!.toList())
        assertFalse(File(remembered.path + ".unfinished").exists())
    }

    @Test
    fun a_half_file_on_a_card_that_is_out_is_deleted_when_it_is_back() {
        File(card, "Films").mkdirs()
        val films = chosen("12AB-34CD:Films") as SaveIn.Folder
        val uri = public.save(arrived("one"), films)!!.moved.uri.replace("film.mkv", "half.zip")
        val half = File(card, "Films/half.zip").apply { writeText("ha") }
        File(remembered.path + ".unfinished").writeText("$uri\n")
        provider.volumes -= "12AB-34CD"
        public.dropUnfinished()
        provider.volumes["12AB-34CD"] = card
        assertTrue(half.exists())
        public.dropUnfinished()
        assertFalse(half.exists())
    }

    // Afterwards.

    @Test
    fun a_list_from_an_older_tether_is_read_as_download_tether() {
        remembered.writeText("""{"a/one/film.mkv":["content://media/external/downloads/7","/storage/emulated/0/Download/Tether/film.mkv"]}""")
        assertEquals(
            Moved("content://media/external/downloads/7", "/storage/emulated/0/Download/Tether/film.mkv", "Download/Tether"),
            public.lookUp("a/one/film.mkv"),
        )
    }

    @Test
    fun a_deleted_file_is_gone_but_one_whose_folder_is_away_is_not() {
        File(card, "Films").mkdirs()
        val films = chosen("12AB-34CD:Films") as SaveIn.Folder
        val moved = public.save(arrived("one"), films)!!.moved
        provider.volumes -= "12AB-34CD"
        assertEquals(Whereabouts.Unreachable, public.whereabouts(moved))
        provider.volumes["12AB-34CD"] = card
        assertEquals(Whereabouts.Here, public.whereabouts(moved))
        FakeFolders.takeBack(films.tree.toUri())
        // Robolectric lets an app read without the permission; a phone does not.
        File(card, "Films/film.mkv").delete()
        assertEquals(Whereabouts.Unreachable, public.whereabouts(moved))
        chosen("12AB-34CD:Films")
        assertEquals(Whereabouts.Gone, public.whereabouts(moved))
    }

    @Test
    fun an_earlier_folder_stays_open_for_as_long_as_the_history_has_a_file_in_it() {
        listOf("A", "B", "C").forEach(::made)
        val a = chosen("primary:A") as SaveIn.Folder
        public.releaseFolders(a)
        val (inA, inB) = arrived("one") to arrived("two", "other.zip")
        val movedA = public.save(inA, a)!!.moved

        // Two changes, one after the other. Nothing was saved in C.
        val c = chosen("primary:C", a) as SaveIn.Folder
        public.releaseFolders(c)
        val b = chosen("primary:B", c) as SaveIn.Folder
        public.releaseFolders(b)
        assertEquals(setOf(a.tree, b.tree), held().toSet())
        public.save(inB, b)
        assertEquals(Whereabouts.Here, public.whereabouts(movedA))

        // An earlier one again: the same permission, and both stay.
        assertEquals(a, chosen("primary:A", b))
        public.releaseFolders(a)
        assertEquals(setOf(a.tree, b.tree), held().toSet())

        // To Download: still both, until their items are deleted.
        public.releaseFolders(SaveIn.Download)
        assertEquals(setOf(a.tree, b.tree), held().toSet())
        public.prune(setOf(inB.path))
        public.releaseFolders(SaveIn.Download)
        assertEquals(listOf(b.tree), held())

        // The history cleared.
        public.prune(emptySet())
        public.releaseFolders(SaveIn.Download)
        assertEquals(emptyList<String>(), held())
    }

    @Test
    fun the_oldest_permission_makes_room_but_never_the_folder_in_use() {
        val all = (0..SaveFolders.MOST).map { made("F$it"); "primary:F$it" }
        val first = chosen(all[0])!!
        for (one in all.subList(1, SaveFolders.MOST)) {
            chosen(one, first)
            Thread.sleep(2)
        }
        assertEquals(SaveFolders.MOST, held().size)
        val last = chosen(all.last(), first) as SaveIn.Folder
        assertEquals(SaveFolders.MOST, held().size)
        assertTrue((first as SaveIn.Folder).tree in held())
        assertTrue(last.tree in held())
        assertFalse(FakeFolders.tree(all[1]).toString() in held())
        // One that is held already needs no room.
        chosen(all[2], last)
        assertEquals(SaveFolders.MOST, held().size)
    }

    // Showing the folder.

    @Test
    fun the_file_manager_is_sent_to_the_folder_the_file_is_in() {
        fun asked(moved: Moved) = folderIntents(moved, "/storage/emulated/0")
        fun start(all: List<Intent>) = all.single { it.`package` == SAMSUNG_FILES }
            .getStringExtra("samsung.myfiles.intent.extra.START_PATH")
        fun file(tree: Uri, id: String) = android.provider.DocumentsContract.buildDocumentUriUsingTree(tree, id).toString()

        val download = asked(Moved("content://media/external/downloads/1", "", "Download"))
        assertEquals("/storage/emulated/0/Download", start(download))
        assertEquals("primary:Download", download[1].data?.lastPathSegment)
        assertEquals(3, download.size)

        val music = asked(Moved(file(FakeFolders.tree("primary:Music/PC"), "primary:Music/PC/a.mp3"), "", "Music/PC"))
        assertEquals("/storage/emulated/0/Music/PC", start(music))
        assertEquals("primary:Music/PC", music[1].data?.lastPathSegment)
        // The phone's list of downloads does not have it.
        assertEquals(2, music.size)

        val films = asked(Moved(file(FakeFolders.tree("12AB-34CD:Films"), "12AB-34CD:Films/a.mkv"), "", "SD card/Films"))
        assertEquals("/storage/12AB-34CD/Films", start(films))
    }
}
