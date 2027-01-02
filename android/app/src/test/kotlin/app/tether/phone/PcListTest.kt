package app.tether.phone

import app.tether.phone.data.PcEntry
import app.tether.phone.data.PcList
import app.tether.phone.data.PcStore
import app.tether.phone.data.pcId
import app.tether.phone.data.pcIdOfFingerprint
import app.tether.phone.link.OutputUse
import app.tether.phone.link.Phase
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.File
import java.io.IOException

/** Every file of a folder, by its path, with what is in it. */
fun contents(folder: File): Map<String, String> = folder.walkTopDown().filter { it.isFile }
    .associate { it.relativeTo(folder).invariantSeparatorsPath to it.readBytes().joinToString("") { b -> "%02x".format(b) } }

/** The files that phone 0.18.0 wrote, see [WriteOldFilesTest]. */
fun oldFiles(what: String): File = File(PcListTest::class.java.getResource("/phone-0.18/$what")!!.toURI())

@RunWith(RobolectricTestRunner::class)
class PcListTest {
    @get:Rule val folder = TemporaryFolder()
    private val root get() = folder.root
    private val file get() = File(root, "pcs.json")
    private val told = mutableListOf<Pair<String, String?>>()
    private fun list() = PcList(root) { was, now -> told += was to now }

    private val a = pcIdOfFingerprint("aa")
    private val b = pcIdOfFingerprint("bb")
    private val c = pcIdOfFingerprint("cc")

    /** As an app of any age pairs a PC in this folder. */
    private fun pair(finger: String, where: String, at: Long = 1) =
        PcStore(File(root, where), FlipBox(), clock = { at }).run {
            saveIdentity(byteArrayOf(1))
            savePaired(recordOf(finger))
        }

    @Test
    fun the_id_is_the_name_of_the_folder_that_the_apps_are_kept_in() {
        // Of a PC whose apps phone 0.18.0 kept.
        val id = File(oldFiles("no_backup"), "apps").list()!!.single()
        assertEquals(id, pcId(recordOf("5a".repeat(32))))
        assertEquals(id, pcId("""{"name":"Other","pc":"${"5a".repeat(32)}","port":1}"""))
        assertEquals(pcId(recordOf("aa")), pcIdOfFingerprint("AA"))
        listOf("", "{}", "no", "[1]").forEach { assertNull(it, pcId(it)) }
    }

    // The first start.

    @Test
    fun what_phone_0_18_kept_is_found_and_not_touched() {
        oldFiles("no_backup").copyRecursively(root)
        val before = contents(root)
        val id = pcIdOfFingerprint("5a".repeat(32))

        val list = list()
        assertEquals(PcList.Now(listOf(PcEntry(id, "pc", "clip/sync.json")), id, id), list.now)
        assertEquals("", list.now.pcs.single().suffix)
        assertEquals(before, contents(root) - "pcs.json")
        assertEquals(
            """{"pcs":[{"id":"$id","link":"pc","sync":"clip/sync.json"}],"chosen":"$id","first":"$id"}""", file.readText(),
        )
        // All of the pairing is there.
        val store = PcStore(File(root, list.now.pcs.single().folder), FlipBox())
        assertArrayEquals("a made-up key of the phone".encodeToByteArray(), store.identity())
        assertEquals(id, pcId(store.record()!!))
        assertEquals(1_790_000_000_000, store.pairedAt())
        assertEquals("my-pc.example.ts.net", store.awayByHand())
        assertEquals("100.101.102.104", store.wakeHelper())
        assertEquals(SampleState, store.lastState())
        assertEquals(OutputUse("headphones", "speakers"), store.outputUse())
        assertEquals(Phase.Online, store.status())
        assertFalse(store.forgotten)
        // And its apps.
        assertTrue(File(root, "apps/$id/pins").isFile)

        // The next start reads what the first one wrote, and writes nothing.
        file.setLastModified(1_000_000)
        assertEquals(list.now, list().now)
        assertEquals(1_000_000, file.lastModified())
        assertTrue(told.isEmpty())
    }

    @Test
    fun interrupted_the_next_start_does_it_again() {
        pair("aa", "pc")
        // Ended while writing: Android's own half file, and none under the name.
        File(root, "pcs.json.new").writeText("""{"pcs":[{"id":""")
        assertEquals(a, list().now.chosen)
        assertEquals(a, list().now.chosen)
        // And as if it had never run.
        file.delete()
        assertEquals(a, list().now.first)
    }

    @Test
    fun a_damaged_file_is_made_anew_from_the_folders() {
        pair("aa", "pc", at = 5)
        pair("bb", "pcs/$b", at = 9)
        // Of another PC than it is named after.
        pair("bb", "pcs/$c", at = 20)
        for (bad in listOf("", "{", "[]", "{}", """{"pcs":[{"id":"../x","link":"pc"}]}""", """{"pcs":[{"id":"$a","link":"../pc"}]}""",
            """{"pcs":[{"id":"$a","link":"pcs/$b"}]}""", """{"pcs":[{"id":"$a","link":"pc"},{"id":"$a","link":"pcs/$a"}]}""", "\u0000\u0000")) {
            file.writeText(bad)
            assertEquals(bad, PcList.Now(listOf(PcEntry(a, "pc"), PcEntry(b, "pcs/$b")), chosen = b, first = a), list().now)
            assertEquals(bad, list().now, list().now)
        }
        assertFalse(File(root, "pcs/$c").exists())
    }

    @Test
    fun without_a_pc_nothing_is_written() {
        assertEquals(PcList.Now(), list().now)
        // A key from a pairing that was refused stays for the next one, as ever.
        PcStore(File(root, "pc"), FlipBox()).saveIdentity(byteArrayOf(1))
        repeat(2) { assertEquals(PcList.Now(), list().now) }
        assertFalse(file.exists())
        assertTrue(File(root, "pc/identity.bin").exists())
        assertEquals(PcEntry(a, "pc"), list().placeFor(a))
    }

    @Test
    fun a_record_that_cannot_be_read_loses_nobody() {
        pair("aa", "pc")
        pair("bb", "pcs/$b")
        list()
        val now = list().now
        File(root, "pc/pc.json").writeText("{")
        File(root, "pcs/$b/pc.json").writeText("")
        assertEquals(now, list().now)
        file.delete()
        assertEquals(PcList.Now(), list().now)
        assertTrue(File(root, "pcs/$b/identity.bin").exists() && File(root, "pc/identity.bin").exists())
    }

    // An older app in between.

    @Test
    fun an_older_app_finds_its_pairing_and_may_remove_it() {
        pair("aa", "pc")
        val before = contents(File(root, "pc"))
        list()
        assertEquals(before, contents(File(root, "pc")))

        PcStore(File(root, "pc"), FlipBox()).clear()
        assertEquals(PcList.Now(), list().now)
        assertEquals(listOf<Pair<String, String?>>(a to null), told)
        told.clear()
        // It is known from then on.
        assertEquals(PcList.Now(), list().now)
        assertTrue(told.isEmpty())
    }

    @Test
    fun an_older_app_may_pair_another_pc() {
        pair("aa", "pc")
        list()
        pair("bb", "pc")
        assertEquals(PcList.Now(listOf(PcEntry(b, "pc")), b, b), list().now)
        assertEquals(listOf<Pair<String, String?>>(a to b), told)
        told.clear()
        assertEquals(b, list().now.chosen)
        assertTrue(told.isEmpty())
    }

    @Test
    fun an_older_app_may_pair_one_that_is_in_the_list_or_while_none_is_in_its_folder() {
        pair("aa", "pc")
        pair("bb", "pcs/$b")
        list()
        pair("bb", "pc")
        assertEquals(PcList.Now(listOf(PcEntry(b, "pc")), b, b), list().now)
        assertFalse(File(root, "pcs/$b").exists())

        file.delete()
        PcStore(File(root, "pc"), FlipBox()).clear()
        pair("bb", "pcs/$b")
        assertEquals(PcList.Now(listOf(PcEntry(b, "pcs/$b")), b, b), list().now)
        pair("cc", "pc")
        assertEquals(PcList.Now(listOf(PcEntry(c, "pc"), PcEntry(b, "pcs/$b")), c, c), list().now)
    }

    // Changes.

    @Test
    fun pcs_come_take_the_place_of_another_and_go() {
        val list = list()
        fun add(finger: String, id: String) = list.placeFor(id).also {
            pair(finger, it.folder)
            list.add(it)
            assertEquals(list.now, list().now)
        }
        assertEquals(PcEntry(a, "pc"), add("aa", a))
        assertEquals(PcList.Now(listOf(PcEntry(a, "pc")), a, a), list.now)

        // Another in its place has a folder of its own, and the widgets.
        val other = list.placeFor(b)
        assertEquals(PcEntry(b, "pcs/$b"), other)
        assertEquals("_$b", other.suffix)
        pair("bb", other.folder)
        PcStore(File(root, "pc"), FlipBox()).discard()
        list.replace(a, other)
        assertEquals(PcList.Now(listOf(other), b, b), list.now)
        assertEquals(list.now, list().now)

        // A second one leaves them where they are.
        add("cc", c)
        assertEquals(PcList.Now(listOf(other, PcEntry(c, "pcs/$c")), c, b), list.now)
        list.choose(b)
        list.choose(a)
        assertEquals(b, list().now.chosen)

        PcStore(File(root, other.folder), FlipBox()).discard()
        list.remove(b)
        assertEquals(PcList.Now(listOf(PcEntry(c, "pcs/$c")), c, null), list.now)
        assertEquals(list.now, list().now)
        PcStore(File(root, "pcs/$c"), FlipBox()).discard()
        list.remove(c)
        assertEquals(PcList.Now(), list().now)
        // Nobody is left: the next one is where an older app looks.
        assertEquals(PcEntry(a, "pc"), add("aa", a))
        assertEquals(a, list.now.first)
    }

    @Test
    fun a_folder_without_an_entry_goes_at_the_start() {
        pair("aa", "pc")
        list()
        // A pairing that was under way, and one that had its answer but not its place.
        PcStore(File(root, "pcs/$b"), FlipBox()).saveIdentity(byteArrayOf(1))
        pair("cc", "pcs/$c")
        assertEquals(a, list().now.pcs.single().id)
        assertEquals(emptyList<String>(), File(root, "pcs").list().orEmpty().toList())
    }

    @Test
    fun a_full_phone_keeps_what_it_has() {
        pair("aa", "pc")
        // Nothing can be written under that name.
        assertTrue(File(root, "pcs.json.new").apply { mkdirs() }.resolve("x").createNewFile())
        val list = list()
        assertEquals(a, list.now.chosen)
        assertThrows(IOException::class.java) { list.add(list.placeFor(b)) }
        assertEquals(a, list.now.chosen)
        assertFalse(file.exists())

        // One in the place of the old one has its folder, which says it at the next start.
        pair("bb", "pcs/$b")
        PcStore(File(root, "pc"), FlipBox()).discard()
        list.replace(a, PcEntry(b, "pcs/$b"))
        assertEquals(b, list.now.chosen)
        assertEquals(list.now, list().now)
        PcStore(File(root, "pcs/$b"), FlipBox()).discard()
        list.remove(b)
        pair("cc", "pc")
        list.add(list.placeFor(c))
        assertEquals(PcList.Now(listOf(PcEntry(c, "pc")), c, c), list.now)
        assertEquals(list.now, list().now)
    }

    @Test
    fun ended_while_one_pc_takes_the_place_of_another_the_new_one_is_there() {
        pair("aa", "pc")
        list()
        pair("bb", "pcs/$b")
        // Until the old one is gone, it is the one.
        assertEquals(a, list().now.chosen)
        pair("bb", "pcs/$b")
        PcStore(File(root, "pc"), FlipBox()).discard()
        assertEquals(PcList.Now(listOf(PcEntry(b, "pcs/$b")), b, b), list().now)
        assertEquals(list().now, list().now)
        // And has its widgets.
        assertEquals(listOf<Pair<String, String?>>(a to b), told)
    }

    @Test
    fun ended_while_the_old_one_is_cleared_the_new_one_is_there_with_its_key() {
        val files = listOf("pc.json", "identity.bin", "paired_at")
        for (cleared in 1..files.size) {
            root.listFiles().orEmpty().forEach { it.deleteRecursively() }
            pair("aa", "pc")
            list()
            pair("bb", "pcs/$b")
            files.take(cleared).forEach { assertTrue(File(root, "pc/$it").delete()) }
            assertEquals("$cleared", PcList.Now(listOf(PcEntry(b, "pcs/$b")), b, b), list().now)
            assertNotNull(PcStore(File(root, "pcs/$b"), FlipBox()).identity())
            assertFalse(File(root, "pc").exists())
        }
    }

    @Test
    fun a_key_goes_only_with_a_pc_that_is_in_the_list_and_has_no_record() {
        pair("aa", "pc")
        list()
        // It is there, and cannot be opened just now.
        val record = File(root, "pc/pc.json")
        val was = record.readBytes()
        record.delete()
        record.mkdirs()
        assertEquals(a, list().now.pcs.single().id)
        assertTrue(File(root, "pc/identity.bin").exists())
        record.delete()
        record.writeBytes(was)
        assertEquals(a, list().now.pcs.single().id)
    }

    // The store of a PC that is gone.

    @Test
    fun whoever_still_holds_the_store_of_a_pc_that_is_gone_finds_and_changes_nothing() {
        var heard = 0
        val store = PcStore(File(root, "pc"), FlipBox(), onStatusChanged = { heard++ })
        store.saveIdentity(byteArrayOf(1))
        store.savePaired(recordOf("aa"))
        assertEquals(1, heard)
        store.discard()
        assertFalse(File(root, "pc").exists())
        pair("bb", "pc")
        val other = contents(root)

        assertNull(store.record())
        assertNull(store.identity())
        assertNull(store.pairedAt())
        store.saveRecord(recordOf("aa", "Late"))
        store.saveLastState(SampleState)
        store.saveStatus(Phase.Off)
        store.saveOutputUse(OutputUse("x", "y"))
        store.forgotten = true
        store.saveAwayByHand("late.example.ts.net")
        store.saveWakeHelper("late.example.ts.net")
        assertFalse(store.forgotten)
        assertThrows(IOException::class.java) { store.savePaired(recordOf("aa")) }
        store.discard()
        assertEquals(other, contents(root))
        assertEquals(1, heard)
        assertNotNull(PcStore(File(root, "pc"), FlipBox()).record())
    }
}
