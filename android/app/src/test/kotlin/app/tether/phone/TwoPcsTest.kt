package app.tether.phone

import android.appwidget.AppWidgetManager
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import app.tether.phone.camera.PrefsCameraMemory
import app.tether.phone.clip.ClipboardEngine
import app.tether.phone.clip.Notices
import app.tether.phone.clip.SyncStatus
import app.tether.phone.data.PcEntry
import app.tether.phone.data.PcStore
import app.tether.phone.data.pcIdOfFingerprint
import app.tether.phone.link.Answer
import app.tether.phone.link.CameraCall
import app.tether.phone.link.Command
import app.tether.phone.link.LinkCode
import app.tether.phone.link.OnceResult
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.quick.Audio
import app.tether.phone.quick.SwitchReceiver
import app.tether.phone.screen.ScreenPrefs
import app.tether.phone.widget.ConfirmActivity
import app.tether.phone.widget.OneWidget
import app.tether.phone.widget.SmallKind
import app.tether.phone.widget.SmallWidgets
import app.tether.phone.widget.TetherWidget
import app.tether.phone.widget.WidgetButton
import app.tether.phone.widget.actionIntent
import kotlinx.coroutines.launch
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import java.io.File
import java.lang.management.ManagementFactory
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/**
 * With two pretend PCs: what was meant for one never reaches the other, whatever happens in between, and
 * nothing runs for one that is not in use.
 */
@RunWith(RobolectricTestRunner::class)
class TwoPcsTest {
    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private val pretend = PretendPcs()
    private val said get() = pretend.said
    private val pcs get() = app.pcs
    private val ab = pcIdOfFingerprint("ab")
    private val cd = pcIdOfFingerprint("cd")
    private var engine: ClipboardEngine? = null

    /** Paired with these, the first in the folder from when there was one; it is the one in use. */
    private fun paired(vararg fingers: String) {
        app.atHome()
        fingers.forEachIndexed { at, finger ->
            val folder = if (at == 0) PcEntry.FIRST else "pcs/${pcIdOfFingerprint(finger)}"
            PcStore(File(app.noBackupFilesDir, folder), FlipBox(), clock = { 100L - at }).run {
                saveIdentity(finger.encodeToByteArray())
                savePaired(recordOf(finger, "PC $finger"))
            }
        }
        app.put("pcs", Pcs(app, FlipBox(), pretend.link))
    }

    /** The app on the screen, and sync with all that hangs on it. */
    private fun everythingRuns() {
        engine = ClipboardEngine(app, FlipBox(), pretend.clip).also { app.put("clipboard", it) }
        pcs.setVisible(true)
        engine!!.serviceStarted()
        running("ab")
    }

    private fun running(finger: String) {
        until("$finger runs") {
            app.repository.ui.value.phase == Phase.Online && engine!!.status.value == SyncStatus.Synced &&
                pretend.count(finger) == 5
        }
    }

    @After
    fun end() {
        HeldHomeScreen.before = {}
        pcs.setVisible(false)
        engine?.serviceStopped()
        pretend.end()
    }

    private fun idle() = shadowOf(Looper.getMainLooper()).idle()

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 15_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what; ${pretend.talks().map { it.pc to it.asked }} $said" }
            idle()
            Thread.sleep(5)
        }
    }

    /** Long enough for something that must not happen. */
    private fun meanwhile() = repeat(60) {
        idle()
        Thread.sleep(5)
    }

    private fun pair(finger: String): () -> Answer<Unit>? {
        var answer: Answer<Unit>? = null
        app.scope.launch { answer = pcs.pair(codeOf(finger), "Test phone") }
        return { answer }
    }

    private fun after(mark: Int) = said.drop(mark)
    private fun told(finger: String, mark: Int = 0) = after(mark).filter { it.startsWith("run $finger") }

    /** All that was open to [old] was shut before the first connection to [new]. */
    private fun assertInTurn(old: String, new: String, mark: Int) {
        val now = after(mark)
        assertTrue("$now", now.lastIndexOf("shut $old") < now.indexOf("open $new"))
        assertEquals(5, now.count { it == "shut $old" })
        assertEquals(emptyList<String>(), now.drop(now.indexOf("open $new")).filter { old in it })
        assertEquals(0, pretend.count(old))
    }

    // The update from phone 0.18.0, which wrote these files.

    @Test
    fun after_the_update_the_phone_is_paired_as_before_and_nothing_starts_anew() {
        app.atHome()
        oldFiles("no_backup").copyRecursively(app.noBackupFilesDir, overwrite = true)
        for (file in oldFiles("prefs").listFiles()!!) {
            app.getSharedPreferences(file.nameWithoutExtension, 0).edit().run {
                file.readLines().filter { it.isNotBlank() }.forEach { line ->
                    val (kind, key, value) = Regex("(\\w+) ([^=]+)=(.*)").matchEntire(line)!!.destructured
                    when (kind) {
                        "Boolean" -> putBoolean(key, value.toBoolean())
                        "Long" -> putLong(key, value.toLong())
                        "Int" -> putInt(key, value.toInt())
                        else -> putString(key, value)
                    }
                }
                commit()
            }
        }
        val history = contents(File(app.noBackupFilesDir, "clip"))
        app.put("pcs", Pcs(app, FlipBox(), pretend.link))
        val finger = "5a".repeat(32)
        engine = ClipboardEngine(app, FlipBox(), pretend.clip).also { app.put("clipboard", it) }
        pcs.setVisible(true)
        engine!!.serviceStarted()
        running(finger)

        val pc = pcs.current.value!!
        assertEquals("My-PC", pc.name())
        // The pairing the history last synced with is still the same one.
        assertFalse("forget" in said)
        assertEquals(history["pairing"], contents(File(app.noBackupFilesDir, "clip"))["pairing"])
        assertEquals(history["sync.json"], contents(File(app.noBackupFilesDir, "clip"))["sync.json"])
        assertEquals(1001, app.ringer.seen(pc.entry))
        assertTrue(ScreenPrefs(app, pc.entry.suffix).match)
        assertEquals(77, PrefsCameraMemory(app, pc = pc.entry.suffix).stopped)
        assertEquals(1, app.appShelf.pins(pc.id).size)
        assertEquals(listOf(WidgetButton.ShutDown), app.settings.prefs.value.smallWidgets[12])
        // The widget as the old app drew it.
        press(actionIntent(app, WidgetButton.Lock, 12))
        until("told") { told(finger).size == 1 }
    }

    // Another PC in the place of the one in use.

    @Test
    fun a_command_on_its_way_while_the_pc_is_replaced_never_reaches_the_new_one() {
        paired("ab")
        everythingRuns()
        val old = pcs.current.value!!
        pretend.holdUp("ab", "run")
        old.repository.send(Command.ShutDown)
        until("it is on its way") { pretend.talks().any { "run" in it.asked } }
        // And one more that waits for its turn behind it.
        old.repository.send(Command.Sleep)
        idle()

        val mark = said.size
        val answer = pair("cd")
        until("replaced") { answer() is Answer.Ok }
        assertEquals(cd, pcs.current.value!!.id)
        running("cd")
        pretend.goOn("ab", "run")
        meanwhile()
        assertInTurn("ab", "cd", mark)
        assertEquals(emptyList<String>(), said.filter { it.startsWith("run") })

        // What is said from here on is for the new one.
        pcs.current.value!!.repository.send(Command.Lock)
        until("told") { told("cd").size == 1 }
        assertEquals(listOf(cd), pcs.ids())
        // Its old key is gone, and with it the folder.
        assertFalse(File(app.noBackupFilesDir, PcEntry.FIRST).exists())
    }

    @Test
    fun whoever_still_holds_the_old_pc_reaches_nobody() {
        paired("ab")
        everythingRuns()
        val old = pcs.current.value!!
        // As a screen has them, made before.
        val look = old.downloadLook()
        val answer = pair("cd")
        until("replaced") { answer() is Answer.Ok }
        running("cd")
        val mark = said.size

        var once: OnceResult? = null
        app.scope.launch { once = old.repository.once { Command.ShutDown } }
        old.repository.send(Command.ShutDown)
        old.repository.wake()
        old.repository.setVisible(true)
        look.link("https://example.org/a.iso")
        until("answered") { once != null }
        assertEquals(OnceResult.NotPaired, once)
        meanwhile()
        old.repository.setVisible(false)
        assertNull(old.name())
        assertEquals(emptyList<String>(), after(mark).filter { "ab" in it || it.startsWith("run") || it.startsWith("wake") })
    }

    @Test
    fun a_connection_that_is_being_made_meanwhile_is_shut_as_soon_as_it_is_there() {
        paired("ab")
        pretend.holdUp("ab", "open")
        engine = ClipboardEngine(app, FlipBox(), pretend.clip).also { app.put("clipboard", it) }
        pcs.setVisible(true)
        engine!!.serviceStarted()
        until("all are called") { said.count { it == "open ab" } == 4 }
        val answer = pair("cd")
        until("replaced") { answer() is Answer.Ok }
        running("cd")
        pretend.goOn("ab", "open")
        until("all are shut") { said.count { it == "shut ab" } == 4 }
        meanwhile()
        assertEquals(0, pretend.count("ab"))
        assertEquals(4, said.count { it == "open ab" })
        // Nothing was asked over them.
        assertFalse("sync ab" in said)
        assertEquals(SyncStatus.Synced, engine!!.status.value)
    }

    /** A PC that has hung would hold them for long. */
    @Test
    fun calls_that_get_no_answer_are_shut_as_well_when_the_pc_is_replaced() {
        paired("ab")
        pretend.holdUp("ab", "sync")
        engine = ClipboardEngine(app, FlipBox(), pretend.clip).also { app.put("clipboard", it) }
        pcs.setVisible(true)
        engine!!.serviceStarted()
        until("sync waits") { pretend.talks().any { "sync" in it.asked } }
        until("the sound is offered") { pretend.talks().any { "sound" in it.asked } }
        // Something to report of the sound, which has a connection of its own.
        pretend.holdUp("ab", "report")
        pretend.sound("ab", """{"do":"set_volume","percent":80}""")
        until("the report waits") { pretend.talks().any { it.asked == setOf("report") } }
        assertEquals(6, pretend.count("ab"))

        val mark = said.size
        val answer = pair("cd")
        until("replaced") { answer() is Answer.Ok }
        running("cd")
        val now = after(mark)
        assertEquals(6, now.count { it == "shut ab" })
        assertTrue("$now", now.lastIndexOf("shut ab") < now.indexOf("open cd"))
        assertEquals(0, pretend.count("ab"))
    }

    @Test
    fun until_the_new_pc_says_yes_everything_stays() {
        paired("ab")
        everythingRuns()
        val old = pcs.current.value!!
        pretend.holdUp("cd", "pair")
        val files = contents(File(app.noBackupFilesDir, PcEntry.FIRST))
        val mark = said.size

        val cancelled = pair("cd")
        until("asked") { "pair cd" in said }
        pcs.cancelPairing()
        // Another code, while the first PC still asks its person.
        pretend.holdUp("ef", "pair")
        val answer = pair("ef")
        until("asked too") { "pair ef" in said }
        pretend.goOn("cd", "pair")
        meanwhile()
        // Its yes came too late.
        assertNull(cancelled())
        assertSame(old, pcs.current.value)
        assertEquals(files, contents(File(app.noBackupFilesDir, PcEntry.FIRST)))
        assertEquals(0, after(mark).count { it == "shut ab" })

        pretend.goOn("ef", "pair")
        until("replaced") { answer() is Answer.Ok }
        assertEquals(listOf(pcIdOfFingerprint("ef")), pcs.ids())
        running("ef")
        assertFalse(File(app.noBackupFilesDir, "pcs/$cd").exists())
    }

    @Test
    fun the_same_code_twice_is_one_pairing() {
        paired("ab")
        pretend.holdUp("cd", "pair")
        val first = pair("cd")
        until("asked") { "pair cd" in said }
        pcs.cancelPairing()
        val second = pair("cd")
        until("asked again") { said.count { it == "pair cd" } == 2 }
        pretend.goOn("cd", "pair")
        until("paired") { second() is Answer.Ok }
        meanwhile()
        assertNull(first())
        assertEquals(cd, pcs.current.value!!.id)
        assertNotNull(pcs.current.value!!.store.record())
        assertNotNull(pcs.current.value!!.store.identity())
    }

    @Test
    fun the_same_pc_once_more_keeps_its_place_and_its_key() {
        paired("ab")
        everythingRuns()
        val pc = pcs.current.value!!
        pc.store.saveAwayByHand("my-pc.example.ts.net")
        val answer = pair("ab")
        until("paired") { answer() is Answer.Ok }
        running("ab")
        assertSame(pc, pcs.current.value)
        assertEquals("ab", pc.store.identity()!!.decodeToString())
        assertEquals("my-pc.example.ts.net", pc.store.awayByHand())
    }

    @Test
    fun what_was_entered_by_hand_goes_with_the_phone_to_the_new_pc() {
        paired("ab")
        app.store.saveAwayByHand("my-pc.example.ts.net")
        app.store.saveWakeHelper("100.101.102.104")
        val answer = pair("cd")
        until("replaced") { answer() is Answer.Ok }
        assertEquals("my-pc.example.ts.net" to "100.101.102.104", app.store.run { awayByHand() to wakeHelper() })
        // A key of its own.
        assertFalse("ab" == app.store.identity()!!.decodeToString())
    }

    @Test
    fun a_code_without_a_fingerprint_is_no_code() {
        paired("ab")
        var answer: Answer<Unit>? = null
        app.scope.launch { answer = pcs.pair("tether1:e30", "Test phone") }
        until("answered") { answer != null }
        assertEquals(Answer.Error(LinkCode.BadCode), answer)
        assertEquals(listOf(ab), pcs.ids())
    }

    // Two that are paired at once, one of them in use.

    @Test
    fun only_the_pc_in_use_has_connections_and_the_other_gets_them_after_the_first_ones_are_shut() {
        paired("ab", "cd")
        everythingRuns()
        meanwhile()
        assertEquals(listOf(ab, cd), pcs.ids())
        assertEquals(emptyList<String>(), said.filter { "cd" in it })

        val mark = said.size
        val other = pcs.find(cd)!!
        assertNotSame(other, pcs.current.value)
        pcs.choose(other)
        running("cd")
        meanwhile()
        assertInTurn("ab", "cd", mark)
        assertSame(other, pcs.current.value)

        // And back: the same object, with the same key.
        val again = said.size
        pcs.choose(pcs.find(ab)!!)
        running("ab")
        assertInTurn("cd", "ab", again)
    }

    @Test
    fun a_pc_that_is_not_in_use_neither_rings_nor_turns_the_sound() {
        paired("ab", "cd")
        everythingRuns()
        val old = pcs.current.value!!
        pcs.choose(pcs.find(cd)!!)
        running("cd")
        pretend.rings("ab", 1001)
        pretend.sound("ab", """{"do":"next"}""")
        meanwhile()
        assertFalse(app.ringer.ringing.value)
        // Each counts by itself: the same number from another PC is another call.
        pretend.rings("cd", 1001)
        until("it rings") { app.ringer.ringing.value }
        assertEquals(cd, app.ringer.caller!!.id)
        app.ringer.stop()
        assertEquals(1001L to 0L, app.ringer.seen(pcs.find(cd)!!.entry) to app.ringer.seen(old.entry))
    }

    @Test
    fun the_camera_answers_the_pc_in_use_only() {
        paired("ab", "cd")
        val old = app.camera.waitOf(pcs.find(ab)!!)
        val new = app.camera.waitOf(pcs.find(cd)!!)
        app.settings.setCamera(true)
        assertNotNull(old.ready())
        assertNull(new.ready())
        pcs.choose(pcs.find(cd)!!)
        assertNull(old.ready())
        assertNotNull(new.ready())
        old.called(CameraCall(5))
        assertEquals(0L, new.ready()!!.seen)
        assertEquals(0L, old.pressed())
    }

    @Test
    fun removed_the_other_one_is_used_and_without_any_there_is_none() {
        paired("ab", "cd")
        everythingRuns()
        val mark = said.size
        app.removePc()
        until("the other") { pcs.current.value?.id == cd }
        running("cd")
        assertInTurn("ab", "cd", mark)
        assertEquals(listOf(cd), pcs.ids())
        app.removePc()
        until("none") { pcs.current.value == null }
        until("nothing is open") { pretend.talks().isEmpty() }
        until("said") { engine!!.status.value == SyncStatus.NotPaired }
        assertEquals(emptyList<String>(), pcs.ids())
        assertNull(pcs.find(null))
        assertEquals(0, pretend.talks().size)
    }

    // Presses from outside the app.

    private fun press(intent: Intent) {
        app.sendBroadcast(intent)
        idle()
    }

    @Test
    fun a_widgets_press_goes_to_its_pc_and_from_before_there_were_several_to_the_first() {
        paired("ab", "cd")
        pcs.choose(pcs.find(cd)!!)
        press(actionIntent(app, WidgetButton.Lock, pc = ab))
        until("the first") { told("ab").size == 1 }
        press(actionIntent(app, WidgetButton.Lock, pc = cd))
        until("the other") { told("cd").size == 1 }
        // As phone 0.18.0 drew them.
        press(actionIntent(app, WidgetButton.Sleep))
        until("the first again") { told("ab").size == 2 }
        press(actionIntent(app, WidgetButton.Wake, 5))
        until("woken") { "wake ab" in said }
        // None of these connections stays.
        until("all are shut") { pretend.talks().isEmpty() }

        // Gone: nobody gets it.
        val pc = pcs.find(ab)!!
        app.scope.launch { pcs.remove(pc) }
        until("removed") { pcs.ids() == listOf(cd) }
        val mark = said.size
        press(actionIntent(app, WidgetButton.ShutDown, pc = ab))
        press(actionIntent(app, WidgetButton.Wake, 5))
        press(actionIntent(app, WidgetButton.Sleep))
        meanwhile()
        assertEquals(emptyList<String>(), after(mark))
    }

    @Test
    fun the_question_before_shut_down_keeps_the_pc_it_was_asked_about() {
        paired("ab")
        val intent = Intent(app, ConfirmActivity::class.java).putExtra("button", WidgetButton.ShutDown.name)
        val asked = Robolectric.buildActivity(ConfirmActivity::class.java, intent).create()
        assertFalse(asked.get().isFinishing)
        val confirmed = actionIntent(app, WidgetButton.ShutDown, pc = ab)
        val answer = pair("cd")
        until("replaced") { answer() is Answer.Ok }
        press(confirmed)
        meanwhile()
        assertEquals(emptyList<String>(), said.filter { it.startsWith("run") })
    }

    private fun place(provider: Class<*> = OneWidget::class.java): Int {
        val manager = app.getSystemService(AppWidgetManager::class.java)
        @Suppress("UNCHECKED_CAST")
        return shadowOf(manager).createWidget(provider as Class<android.appwidget.AppWidgetProvider>, R.layout.widget_one)
    }

    @Test
    fun widgets_from_before_belong_to_the_first_pc_and_new_ones_to_the_one_in_use() {
        paired("ab")
        val before = place()
        assertEquals(ab, app.settings.widgetPc(before))
        val answer = pair("cd")
        until("replaced") { answer() is Answer.Ok }
        // In the place of the old PC, also on the home screen: as it always was.
        assertEquals(cd, app.settings.widgetPc(before))

        app.removePc()
        until("none") { pcs.current.value == null }
        assertNull(app.settings.widgetPc(before))
        val next = pair("ab")
        until("paired") { next() is Answer.Ok }
        assertEquals(ab, app.settings.widgetPc(before))
    }

    @Test
    fun with_two_pcs_a_new_widget_is_for_the_one_in_use() {
        paired("ab", "cd")
        val one = place()
        pcs.choose(pcs.find(cd)!!)
        val other = place()
        SmallWidgets.updateAll(app)
        val large = place(TetherWidget::class.java)
        assertEquals(listOf(ab, cd, cd), listOf(one, other, large).map(app.settings::widgetPc))
        assertEquals("PC ab", TetherWidget.model(app, pcs.find(app.settings.widgetPc(one))).pcName)
        assertEquals(2, SmallWidgets.placed(app).count { it.kind == SmallKind.One })
    }

    /** Each of these at the same time as the others, until all are done. */
    private fun together(vararg what: () -> Unit) {
        val wrong = CopyOnWriteArrayList<Throwable>()
        val threads = what.map { thread(isDaemon = true) { runCatching(it).onFailure(wrong::add) } }
        val jvm = ManagementFactory.getThreadMXBean()
        val end = System.currentTimeMillis() + 60_000
        while (threads.any { it.isAlive }) {
            threads.forEach { it.join(20) }
            val stuck = jvm.findDeadlockedThreads()?.let { jvm.getThreadInfo(it, 12).joinToString("\n") }
            assertNull(stuck, stuck)
            check(System.currentTimeMillis() < end) { "not done" }
        }
        assertEquals(emptyList<Throwable>(), wrong)
    }

    @Test
    fun news_of_two_pcs_at_once_does_not_hold_up_either() {
        paired("ab", "cd")
        app.settings.setWidgetPc(place(), ab)
        app.settings.setWidgetPc(place(), cd)
        // Each change draws the widgets of both.
        fun changes(id: String): () -> Unit = {
            val store = pcs.find(id)!!.store
            repeat(500) { store.saveStatus(if (it % 2 == 0) Phase.Off else Phase.Online) }
        }
        together(changes(ab), changes(cd))
    }

    @Test
    fun news_of_two_pcs_does_not_hold_up_the_one_who_changes_between_them() {
        paired("ab", "cd")
        app.settings.setWidgetPc(place(), ab)
        app.settings.setWidgetPc(place(), cd)
        val both = listOf(ab, cd).map { id ->
            thread(isDaemon = true) {
                repeat(500) { pcs.find(id)!!.store.saveStatus(if (it % 2 == 0) Phase.Off else Phase.Online) }
            }
        }
        val watch = thread(isDaemon = true) {
            val jvm = ManagementFactory.getThreadMXBean()
            while (both.any { it.isAlive }) {
                Thread.sleep(50)
                val stuck = jvm.findDeadlockedThreads() ?: continue
                System.err.println(jvm.getThreadInfo(stuck, 25).joinToString("\n"))
                // The test's own thread is one of them, and there is no other way to end it.
                Runtime.getRuntime().halt(7)
            }
        }
        var chosen = 0
        while (both.any { it.isAlive }) {
            pcs.choose(pcs.find(if (chosen++ % 2 == 0) cd else ab)!!)
            TetherWidget.update(app)
            idle()
        }
        watch.join()
        assertTrue("$chosen", chosen > 2)
    }

    /** Draws on another thread in the moment in which the widget [id] gets another PC or none; [new] is nobody's yet. */
    private fun drawnWhenGiven(id: Int, new: Int? = null, work: () -> Unit) {
        val settings = app.getSharedPreferences("settings", Context.MODE_PRIVATE)
        val was = app.settings.widgetPc(id)
        val drawn = mutableListOf<Thread>()
        val given = SharedPreferences.OnSharedPreferenceChangeListener { _, key ->
            if (key == "widget_pc_$id" && drawn.isEmpty() && app.settings.widgetPc(id) != was) {
                new?.let { settings.edit().remove("widget_pc_$it").commit() }
                // It may have to wait until the list is written too.
                drawn += thread { TetherWidget.update(app) }.apply { join(1_000) }
            }
        }
        settings.registerOnSharedPreferenceChangeListener(given)
        work()
        settings.unregisterOnSharedPreferenceChangeListener(given)
        drawn.single().join()
    }

    @Test
    fun a_drawing_while_the_last_pc_goes_does_not_give_it_its_widget_back() {
        paired("ab")
        val widget = place()
        assertEquals(ab, app.settings.widgetPc(widget))
        drawnWhenGiven(widget) {
            app.removePc()
            until("none") { pcs.current.value == null }
        }
        assertNull(app.settings.widgetPc(widget))
        val next = pair("cd")
        until("paired") { next() is Answer.Ok }
        SmallWidgets.updateAll(app)
        assertEquals(cd, app.settings.widgetPc(widget))
    }

    @Test
    fun a_drawing_while_another_takes_its_place_does_not_give_the_old_pc_a_widget() {
        paired("ab")
        val widget = place()
        val new = place()
        drawnWhenGiven(widget, new) {
            val answer = pair("cd")
            until("replaced") { answer() is Answer.Ok }
        }
        assertEquals(listOf(cd, cd), listOf(widget, new).map(app.settings::widgetPc))
    }

    @Test
    fun of_two_changes_at_once_the_widget_shows_the_last() {
        paired("ab")
        val manager = shadowOf(app.getSystemService(AppWidgetManager::class.java))
        val id = manager.createWidget(TetherWidget::class.java, R.layout.widget)
        fun texts(view: View): List<String> = when (view) {
            is TextView -> listOf(view.text.toString())
            is ViewGroup -> (0 until view.childCount).flatMap { texts(view.getChildAt(it)) }
            else -> emptyList()
        }
        val store = app.store
        val drawing = CountDownLatch(1)
        val second = CountDownLatch(1)
        // The first has looked, and is held up until the second is through, should that overtake it.
        HeldHomeScreen.before = {
            HeldHomeScreen.before = {}
            drawing.countDown()
            second.await(500, TimeUnit.MILLISECONDS)
        }
        together({ store.saveStatus(Phase.NoNetwork) }, {
            drawing.await()
            store.saveStatus(Phase.Online)
            second.countDown()
        })
        val shown = texts(manager.getViewFor(id))
        TetherWidget.update(app)
        assertEquals(texts(manager.getViewFor(id)), shown)
        store.saveStatus(Phase.NoNetwork)
        assertNotEquals("the two look different", texts(manager.getViewFor(id)), shown)
    }

    @Test
    fun the_sound_button_of_a_notice_turns_the_sound_of_the_pc_it_named() {
        paired("ab", "cd")
        fun tap(what: String, pc: String?) = press(Intent(app, SwitchReceiver::class.java).setAction(what).ofPc(pc))
        pretend.says("ab", PcState(volume = 10, phoneAudioPaused = false))
        pretend.says("cd", PcState(volume = 10, phoneAudioPaused = false))
        pcs.choose(pcs.find(cd)!!)
        tap(SwitchReceiver.AUDIO_OFF, ab)
        until("the first") { told("ab").size == 1 }
        // As one from before the update.
        tap(SwitchReceiver.AUDIO_OFF, null)
        until("the first again") { told("ab").size == 2 }
        tap(SwitchReceiver.AUDIO_OFF, pcIdOfFingerprint("ef"))
        meanwhile()
        assertEquals(emptyList<String>(), told("cd"))

        // The tile is for the one in use.
        var now: Audio? = null
        app.scope.launch { now = app.switches.audio(false) }
        until("the one in use") { told("cd").size == 1 && now != null }
    }

    @Test
    fun the_notice_of_downloads_names_its_pc() {
        paired("ab", "cd")
        val open = Intent(app, MainActivity::class.java).setAction(Notices.ACTION_DOWNLOADS)
        assertEquals(ab, pcs.find(pcOf(open))!!.id)
        assertEquals(cd, pcs.find(pcOf(Intent(open).ofPc(cd)))!!.id)
        assertNull(pcs.find(pcOf(Intent(open).ofPc(pcIdOfFingerprint("ef")))))
        assertFalse(Intent(open).ofPc(ab).filterEquals(Intent(open).ofPc(cd)))
    }
}
