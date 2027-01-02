package app.tether.phone

import app.tether.phone.apps.AppShelf
import app.tether.phone.data.PcStore
import app.tether.phone.data.pcId
import app.tether.phone.link.PcApp
import app.tether.phone.link.PcApps
import java.io.File
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** What the phone keeps of the PC's apps. */
@RunWith(RobolectricTestRunner::class)
class AppShelfTest {
    @get:Rule val folder = TemporaryFolder()

    private val store by lazy { PcStore(folder.newFolder("pc"), FlipBox()) }
    private val kept by lazy { folder.newFolder("kept") }
    private val cache by lazy { folder.newFolder("cache") }
    private val shelf by lazy { AppShelf(kept, cache, mostIcons = 1000) { listOfNotNull(store.record()?.let(::pcId)) } }

    private val music = PcApp("00000000000000a1", "Music", 5)
    private val browser = PcApp("00000000000000b2", "Browser", 6)
    private val list = PcApps(-11, listOf(browser, music))

    private fun paired(pc: String): String {
        store.savePaired("""{"pc":"$pc","name":"My-PC"}""")
        return pcId(store.record()!!)!!
    }

    private fun files() = (kept.walk() + cache.walk()).filter { it.isFile }.map { it.name }.toList()

    @Test
    fun the_list_and_the_pins_come_back_for_the_pc_they_belong_to() {
        val one = paired("ab")
        assertEquals(null to emptyList<String>(), shelf.list(one) to shelf.pins(one))
        shelf.saveList(one, list)
        shelf.savePins(one, listOf(music.id, browser.id))
        assertEquals(list, shelf.list(one))
        // In the order they were pinned.
        assertEquals(listOf(music.id, browser.id), shelf.pins(one))

        val other = paired("cd")
        assertNotEquals(one, other)
        assertNull(shelf.list(other))
        assertEquals(emptyList<String>(), shelf.pins(other))
        assertEquals(one, paired("ab"))
        assertEquals(list, shelf.list(one))
    }

    @Test
    fun what_was_damaged_is_as_good_as_nothing() {
        val pc = paired("ab")
        shelf.saveList(pc, list)
        shelf.savePins(pc, listOf(music.id))
        kept.walk().filter { it.isFile }.forEach { it.writeText("{\"rev\":1\n../../x\n${music.id}\n${music.id}") }
        assertNull(shelf.list(pc))
        assertEquals(listOf(music.id), shelf.pins(pc))
    }

    @Test
    fun a_pc_that_is_no_longer_paired_leaves_nothing_behind() {
        val one = paired("ab")
        shelf.saveList(one, list)
        shelf.savePins(one, listOf(music.id))
        shelf.saveIcons(one, mapOf(music to pngHead(96, 96)))
        // The same PC, paired once more: its pins stay.
        paired("ab")
        shelf.tidy()
        assertEquals(listOf(music.id), shelf.pins(one))
        assertEquals(3, files().size)
        // Another one in its place.
        val other = paired("cd")
        shelf.saveList(other, list)
        shelf.tidy()
        assertEquals(1, files().size)
        assertEquals(list, shelf.list(other))

        store.clear()
        shelf.tidy()
        assertEquals(emptyList<String>(), files())
        // An answer that was still on its way is not written after that.
        shelf.saveList(other, list)
        shelf.savePins(other, listOf(music.id))
        shelf.saveIcons(other, mapOf(music to pngHead(96, 96)))
        assertEquals(emptyList<String>(), files())
    }

    @Test
    fun an_icon_is_kept_until_the_app_has_another_one() {
        val pc = paired("ab")
        assertNull(shelf.icon(pc, music))
        shelf.saveIcons(pc, mapOf(music to pngHead(96, 96), browser to pngHead(48, 48)))
        assertArrayEquals(pngHead(96, 96), shelf.icon(pc, music))
        val changed = music.copy(stamp = 9)
        assertNull(shelf.icon(pc, changed))
        shelf.saveIcons(pc, mapOf(changed to pngHead(64, 64)))
        assertArrayEquals(pngHead(64, 64), shelf.icon(pc, changed))
        assertNull("the old one is gone", shelf.icon(pc, music))
        assertArrayEquals(pngHead(48, 48), shelf.icon(pc, browser))
    }

    @Test
    fun a_file_that_is_no_icon_is_thrown_away() {
        val pc = paired("ab")
        // The second is what a phone that went off in the middle of writing may leave.
        for (left in listOf("nonsense".toByteArray(), pngHead(96, 96, 400).copyOf(300), pngHead(96, 96).copyOf(0))) {
            shelf.saveIcons(pc, mapOf(music to pngHead(96, 96, 400)))
            val file = cache.walk().single { it.isFile }
            file.writeBytes(left)
            assertNull(shelf.icon(pc, music))
            assertTrue(!file.exists())
        }
    }

    @Test
    fun the_icons_used_longest_ago_go_first() {
        val pc = paired("ab")
        val apps = (1L..5).map { PcApp("%016x".format(it), "App $it", 0) }
        apps.take(4).forEachIndexed { i, app ->
            shelf.saveIcons(pc, mapOf(app to pngHead(96, 96, 250)))
            cache.walk().single { it.isFile && app.id in it.name }.setLastModified(1_000_000L * (i + 1))
        }
        // The oldest one is on the screen again.
        shelf.icon(pc, apps[0])
        shelf.saveIcons(pc, mapOf(apps[4] to pngHead(96, 96, 250)))
        assertEquals(listOf(true, false, true, true, true), apps.map { shelf.icon(pc, it) != null })
        assertEquals(1000L, cache.walk().filter { it.isFile }.sumOf(File::length))
    }

    @Test
    fun a_full_phone_only_means_asking_again() {
        val pc = paired("ab")
        kept.deleteRecursively()
        cache.deleteRecursively()
        // Files where the folders would be.
        kept.writeText("")
        cache.writeText("")
        shelf.saveList(pc, list)
        shelf.savePins(pc, listOf(music.id))
        shelf.saveIcons(pc, mapOf(music to pngHead(96, 96)))
        assertNull(shelf.list(pc))
        assertNull(shelf.icon(pc, music))
    }
}
