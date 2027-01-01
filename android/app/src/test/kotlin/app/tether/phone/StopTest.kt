package app.tether.phone

import android.app.NotificationManager
import android.appwidget.AppWidgetManager
import android.content.Intent
import android.os.Looper
import android.service.quicksettings.Tile
import android.view.accessibility.AccessibilityEvent
import app.tether.phone.clip.BootReceiver
import app.tether.phone.clip.ClipService
import app.tether.phone.clip.ClipboardEngine
import app.tether.phone.clip.CopyNoticer
import app.tether.phone.clip.NoticedCopies
import app.tether.phone.clip.Notices
import app.tether.phone.clip.SendTileService
import app.tether.phone.data.Prefs
import app.tether.phone.data.Settings
import app.tether.phone.quick.AudioTileService
import app.tether.phone.quick.SwitchReceiver
import app.tether.phone.quick.SyncTileService
import app.tether.phone.quick.stoppedFace
import app.tether.phone.sound.SongListener
import app.tether.phone.ui.StopWords
import app.tether.phone.widget.OneWidget
import app.tether.phone.widget.TetherWidget
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ServiceController
import org.robolectric.shadows.ShadowToast

/** "Stop Tether in the background": nothing of it runs or starts until it is turned on again. */
@RunWith(RobolectricTestRunner::class)
class StopTest {
    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private val prefs: Prefs get() = app.settings.prefs.value
    private val shadow get() = shadowOf(app)
    private var service: ServiceController<ClipService>? = null

    /** Left by the tests before this one. */
    private val others = alive()

    private fun alive() = Thread.getAllStackTraces().keys.filter { it.isAlive && it.name.startsWith("tether-") }

    /** What the loops of the service run on. */
    private fun threads() = (alive() - others.toSet()).map { it.name }

    private fun idle() = shadowOf(Looper.getMainLooper()).idle()

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 10_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "$what: ${threads()}" }
            idle()
            Thread.sleep(20)
        }
    }

    /** Android runs the service that was asked for. */
    private fun run() {
        assertEquals(ClipService::class.java.name, shadow.nextStartedService?.component?.className)
        service = Robolectric.buildService(ClipService::class.java).create().startCommand(0, 1)
        idle()
    }

    private fun stop() {
        shadow.clearStartedServices()
        app.setStopped(true)
    }

    private fun starts(what: () -> Unit): String? {
        shadow.clearStartedServices()
        what()
        idle()
        return shadow.nextStartedService?.component?.className
    }

    private fun said(what: () -> Unit): String? {
        ShadowToast.reset()
        what()
        idle()
        return ShadowToast.getTextOfLatestToast()
    }

    @After
    fun end() {
        service?.destroy()
    }

    @Test
    fun after_stop_the_service_its_loops_and_its_notice_are_gone_and_come_back() {
        app.clipboard.setSync(true)
        run()
        until("the loops run") { threads().isNotEmpty() }
        assertTrue((app.clipboard as ClipboardEngine).listening)

        stop()
        assertEquals(ClipService::class.java.name, shadow.nextStoppedService?.component?.className)
        service!!.destroy()
        service = null
        until("nothing runs") { threads().isEmpty() }
        assertFalse((app.clipboard as ClipboardEngine).listening)
        // Android takes the service's own with the service; its stand-in here does not.
        val left = app.getSystemService(NotificationManager::class.java).activeNotifications.map { it.id }
        assertEquals(emptyList<Int>(), left - Notices.SERVICE_ID)
        assertTrue(
            "no receiver is left",
            shadow.registeredReceivers.none { it.intentFilter.hasAction(Intent.ACTION_SCREEN_OFF) },
        )
        // The app is opened, and the network moves.
        assertNull(starts { app.clipboard.appShown() })
        assertNull(starts { app.clipboard.networkChanged() })
        assertTrue(threads().isEmpty())

        app.setStopped(false)
        run()
        until("the loops run again") { threads().isNotEmpty() }
    }

    @Test
    fun a_service_that_android_starts_anyway_ends_at_once() {
        stop()
        service = Robolectric.buildService(ClipService::class.java).create().startCommand(0, 1)
        idle()
        assertTrue(shadowOf(service!!.get()).isStoppedBySelf)
        assertTrue(threads().isEmpty())
    }

    @Test
    fun nothing_starts_by_itself_at_boot_after_an_update_or_with_a_widget() {
        val boot = { BootReceiver().onReceive(app, Intent(Intent.ACTION_BOOT_COMPLETED)) }
        val update = { BootReceiver().onReceive(app, Intent(Intent.ACTION_MY_PACKAGE_REPLACED)) }
        assertNotNull(starts(boot))
        stop()
        val manager = app.getSystemService(AppWidgetManager::class.java)
        assertNull(starts(boot))
        assertNull(starts(update))
        assertNull(starts { TetherWidget().onUpdate(app, manager, IntArray(0)) })
        assertNull(starts { OneWidget().onUpdate(app, manager, IntArray(0)) })
        app.setStopped(false)
        assertNotNull(starts(boot))
    }

    @Test
    fun it_is_kept_and_every_other_switch_stays_as_it_was() {
        app.settings.setPcSound(false)
        app.settings.setPcSong(true)
        val before = prefs
        stop()
        // As after a restart of the phone.
        val again = Settings(app).prefs.value
        assertTrue(again.stopped)
        assertFalse(again.sync)
        assertEquals(before, again.copy(stopped = false))
        app.setStopped(false)
        assertEquals(before, prefs)
        assertTrue(prefs.sync)
    }

    @Test
    fun sync_that_was_off_stays_off() {
        app.settings.setSync(false)
        stop()
        assertNull(starts { app.setStopped(false) })
        assertFalse(prefs.sync)
        // And a switch turned meanwhile waits for it.
        stop()
        assertNull(starts { app.switches.setSync(true) })
        assertFalse(prefs.sync)
        assertNotNull(starts { app.setStopped(false) })
        assertTrue(prefs.sync)
    }

    @Test
    fun what_android_binds_does_nothing() {
        stop()
        val noticer = Robolectric.buildService(CopyNoticer::class.java).create().get()
        assertNull(noticer.copies())
        assertNull(starts {
            noticer.onAccessibilityEvent(
                AccessibilityEvent(AccessibilityEvent.TYPE_NOTIFICATION_STATE_CHANGED).apply {
                    className = "android.widget.Toast\$TN"
                },
            )
        })
        assertNull(starts { Robolectric.buildService(SongListener::class.java).create().get().onListenerConnected() })
        app.setStopped(false)
        assertTrue(noticer.copies() is NoticedCopies)
    }

    @Test
    fun a_button_of_an_old_notice_says_it_and_turns_nothing_on() {
        SwitchReceiver().onReceive(app, Intent(SwitchReceiver.SYNC_OFF))
        val notices = shadowOf(app.getSystemService(NotificationManager::class.java))
        assertNotNull(notices.getNotification(Notices.OFF_ID))
        stop()
        assertNull("its notice goes too", notices.getNotification(Notices.OFF_ID))
        for (what in listOf(SwitchReceiver.SYNC_ON, SwitchReceiver.AUDIO_ON, SwitchReceiver.AUDIO_OFF)) {
            assertNull(starts { assertEquals(StopWords.NOW, said { SwitchReceiver().onReceive(app, Intent(what)) }) })
        }
        assertTrue(prefs.stopped)
        assertFalse(prefs.syncSwitch)
        assertNull(notices.getNotification(Notices.OFF_ID))
    }

    @Test
    fun the_tiles_say_it_and_turn_nothing_on() {
        stop()
        assertEquals(Tile.STATE_INACTIVE, stoppedFace.state)
        val sync = Robolectric.buildService(SyncTileService::class.java).create().get()
        val audio = Robolectric.buildService(AudioTileService::class.java).create().get()
        val send = Robolectric.buildService(SendTileService::class.java).create().get()
        for (tile in listOf(sync, audio, send)) {
            tile.onStartListening()
            idle()
            assertEquals(StopWords.TILE, tile.qsTile.subtitle)
            assertNull(starts { assertEquals(StopWords.NOW, said(tile::onClick)) })
            assertNull(shadow.nextStartedActivity)
        }
        assertTrue(prefs.stopped)
        assertTrue(prefs.syncSwitch)
        sync.onStopListening()
        app.setStopped(false)
        sync.onStartListening()
        send.onStartListening()
        idle()
        assertEquals("On", sync.qsTile.subtitle)
        assertNull(send.qsTile.subtitle)
        sync.onStopListening()
    }

    @Test
    fun the_log_is_not_looked_at() {
        stop()
        assertEquals(StopWords.NOW, said { app.clipboard.allowLogs() })
        assertEquals(StopWords.NOW, said { app.clipboard.tryOtherWays() })
        assertFalse(app.clipboard.access.value.logChecking)
    }
}
