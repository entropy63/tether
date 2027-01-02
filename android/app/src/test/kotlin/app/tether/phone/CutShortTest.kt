package app.tether.phone

import android.appwidget.AppWidgetManager
import android.content.Context
import android.os.Looper
import app.tether.phone.data.PcEntry
import app.tether.phone.data.PcList
import app.tether.phone.data.PcStore
import app.tether.phone.data.pcIdOfFingerprint
import app.tether.phone.link.Answer
import app.tether.phone.widget.OneWidget
import app.tether.phone.widget.SmallWidgets
import kotlinx.coroutines.launch
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import java.io.File

/**
 * The app can end at any moment. Each test does one thing and keeps what was on the phone at every step of
 * it, then starts the app anew on each of these: the PCs are the ones from before or the ones from after,
 * each with its key, and no key is left of any other.
 */
@RunWith(RobolectricTestRunner::class)
class CutShortTest {
    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private val root get() = app.noBackupFilesDir
    private val settings get() = app.getSharedPreferences("settings", Context.MODE_PRIVATE)
    private val pretend = PretendPcs()
    private val ab = pcIdOfFingerprint("ab")
    private val cd = pcIdOfFingerprint("cd")
    private val ef = pcIdOfFingerprint("ef")

    /** Paired with these, the first is in use; each has a widget on the home screen, which is returned. */
    private fun paired(vararg pcs: Pair<String, String>): List<Int> {
        app.atHome()
        pcs.forEachIndexed { at, (finger, folder) ->
            PcStore(File(root, folder), FlipBox(), clock = { 100L - at }).run {
                saveIdentity(finger.encodeToByteArray())
                savePaired(recordOf(finger, "PC $finger"))
            }
        }
        start()
        val manager = shadowOf(app.getSystemService(AppWidgetManager::class.java))
        return pcs.map { (finger) ->
            manager.createWidget(OneWidget::class.java, R.layout.widget_one)
                .also { app.settings.setWidgetPc(it, pcIdOfFingerprint(finger)) }
        }
    }

    private fun start() = Pcs(app, FlipBox(), pretend.link).also { app.put("pcs", it) }

    @After
    fun end() {
        ReplacingAtomicFile.step = {}
        pretend.end()
    }

    private fun until(met: () -> Boolean) {
        val end = System.currentTimeMillis() + 15_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not done; ${pretend.said}" }
            shadowOf(Looper.getMainLooper()).idle()
            Thread.sleep(2)
        }
    }

    private fun pair(finger: String) {
        var answer: Answer<Unit>? = null
        app.scope.launch { answer = app.pcs.pair(codeOf(finger), "Test phone") }
        until { answer != null }
        assertEquals(Answer.Ok(Unit), answer)
    }

    private fun remove(id: String) {
        app.removePc(app.pcs.find(id)!!)
        until { app.pcs.find(id) == null }
        shadowOf(Looper.getMainLooper()).idle()
    }

    /** What an app that ends at this step leaves: its files, and its settings. */
    private data class Left(val files: Map<String, List<Byte>>, val settings: Map<String, Any?>)

    private fun left() = Left(
        root.walkTopDown().filter { it.isFile }.associate { it.relativeTo(root).path to it.readBytes().toList() },
        HashMap(settings.all),
    )

    /** Starts the app on everything that [work] leaves on its way, and has [look] look at it. */
    private fun endedAnywhereIn(work: () -> Unit, look: (Pcs) -> Unit) {
        val all = LinkedHashSet<Left>()
        ReplacingAtomicFile.step = { synchronized(all) { all += left() } }
        work()
        ReplacingAtomicFile.step()
        ReplacingAtomicFile.step = {}
        assertTrue("${all.size}", all.size > 4)
        all.forEachIndexed { at, one ->
            root.listFiles().orEmpty().forEach { it.deleteRecursively() }
            one.files.forEach { (path, bytes) ->
                File(root, path).run {
                    parentFile!!.mkdirs()
                    writeBytes(bytes.toByteArray())
                }
            }
            settings.edit().clear().apply {
                one.settings.forEach { (key, value) -> if (value is String) putString(key, value) else putBoolean(key, value as Boolean) }
            }.commit()
            try {
                val pcs = start()
                SmallWidgets.updateAll(app)
                val folders = PcList(root).now.pcs.onEach {
                    val store = PcStore(File(root, it.folder), FlipBox())
                    assertNotNull("${it.folder} has its PC", store.record())
                    assertNotNull("${it.folder} has its key", store.identity())
                }.map { it.folder }
                val keys = root.walkTopDown().filter { it.name == "identity.bin" }
                    .map { it.parentFile!!.relativeTo(root).invariantSeparatorsPath }
                assertEquals("the folders with a key", folders.toSet(), keys.toSet())
                look(pcs)
            } catch (e: AssertionError) {
                throw AssertionError("step $at of ${all.size}, ${one.files.keys}: ${e.message}", e)
            }
        }
    }

    @Test
    fun while_another_takes_the_place_of_the_only_pc() {
        val (widget) = paired("ab" to PcEntry.FIRST)
        endedAnywhereIn({ pair("cd") }) { pcs ->
            val now = pcs.ids().single()
            assertTrue(now, now == ab || now == cd)
            assertEquals(now, pcs.current.value!!.id)
            assertEquals(now, app.settings.widgetPc(widget))
        }
    }

    @Test
    fun while_the_only_pc_is_removed() {
        val (widget) = paired("ab" to PcEntry.FIRST)
        endedAnywhereIn({ remove(ab) }) { pcs ->
            if (pcs.ids().isEmpty()) pair("cd")
            SmallWidgets.updateAll(app)
            assertEquals(pcs.ids().single(), app.settings.widgetPc(widget))
        }
    }

    @Test
    fun while_a_third_takes_the_place_of_a_second_that_took_the_first_ones() {
        val (widget) = paired("cd" to "pcs/$cd")
        endedAnywhereIn({ pair("ef") }) { pcs ->
            val now = pcs.ids().single()
            assertTrue(now, now == cd || now == ef)
            assertEquals(now, app.settings.widgetPc(widget))
        }
    }

    @Test
    fun while_another_takes_the_place_of_one_of_two() {
        for (folder in listOf(PcEntry.FIRST, "pcs/$ab")) {
            root.listFiles().orEmpty().forEach { it.deleteRecursively() }
            val (widget, other) = paired("ab" to folder, "cd" to "pcs/$cd")
            endedAnywhereIn({ pair("ef") }) { pcs ->
                val now = pcs.current.value!!.id
                assertTrue(now, now == ab || now == ef)
                assertEquals(setOf(now, cd), pcs.ids().toSet())
                assertEquals(now, app.settings.widgetPc(widget))
                assertEquals(cd, app.settings.widgetPc(other))
            }
        }
    }

    @Test
    fun while_one_of_two_is_removed_its_widgets_do_not_become_the_others() {
        for (folder in listOf(PcEntry.FIRST, "pcs/$ab")) {
            root.listFiles().orEmpty().forEach { it.deleteRecursively() }
            val (widget, other) = paired("ab" to folder, "cd" to "pcs/$cd")
            endedAnywhereIn({ remove(ab) }) { pcs ->
                assertTrue(cd in pcs.ids())
                assertEquals(ab, app.settings.widgetPc(widget))
                assertEquals(cd, app.settings.widgetPc(other))
            }
        }
    }
}
