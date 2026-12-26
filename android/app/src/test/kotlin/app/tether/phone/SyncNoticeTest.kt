package app.tether.phone

import android.app.Notification
import android.app.NotificationManager
import android.content.ComponentName
import android.content.Intent
import app.tether.phone.clip.ClipService
import app.tether.phone.clip.Notices
import app.tether.phone.clip.SyncNotice
import app.tether.phone.clip.SyncStatus
import app.tether.phone.quick.SwitchReceiver
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf

@RunWith(RobolectricTestRunner::class)
class SyncNoticeTest {
    private val app = RuntimeEnvironment.getApplication()
    private val manager = shadowOf(app.getSystemService(NotificationManager::class.java))
    private val notices = Notices(app)
    private val notice = SyncNotice(notices)

    /** As [ClipService] does it. */
    private fun start() {
        notices.update(SyncStatus.Synced)
        notice.started()
    }

    /** What the person's Clear all, or a swipe, does: Android takes it away and tells. */
    private fun clear(id: Int) {
        val told = shadowOf(manager.getNotification(id).deleteIntent).savedIntent.action
        assertEquals(SwitchReceiver.CLEARED, told)
        app.getSystemService(NotificationManager::class.java).cancel(id)
        notice.cleared(SyncStatus.Synced, true)
    }

    private fun shown() = listOf(Notices.SERVICE_ID, Notices.RETURNED_ID).filter { manager.getNotification(it) != null }
    private fun labels(id: Int) = manager.getNotification(id).actions.map { it.title.toString() }

    @Test
    fun a_cleared_notice_comes_back_each_time_with_hide() {
        start()
        assertEquals(listOf(Notices.SERVICE_ID), shown())
        clear(Notices.SERVICE_ID)
        repeat(3) {
            assertEquals(listOf(Notices.RETURNED_ID), shown())
            assertEquals(listOf("Hide", "Sync off", "Audio off"), labels(Notices.RETURNED_ID))
            clear(Notices.RETURNED_ID)
        }
    }

    @Test
    fun hide_takes_it_away_until_sync_starts_again() {
        start()
        clear(Notices.SERVICE_ID)
        notice.hide()
        assertEquals(emptyList<Int>(), shown())
        notice.show(SyncStatus.Waiting, null)
        assertEquals("a change does not bring it back", emptyList<Int>(), shown())
        // Android tells of an older clearing only now.
        notice.cleared(SyncStatus.Synced, true)
        assertEquals(emptyList<Int>(), shown())
        notice.stopped()
        start()
        assertEquals(listOf(Notices.SERVICE_ID), shown())
    }

    @Test
    fun a_change_is_shown_on_the_one_that_is_there() {
        start()
        notice.show(SyncStatus.Waiting, null)
        assertEquals(listOf(Notices.SERVICE_ID), shown())
        clear(Notices.SERVICE_ID)
        notice.show(SyncStatus.Waiting, null)
        assertEquals(listOf(Notices.RETURNED_ID), shown())
        assertEquals(listOf("Hide", "Sync off"), labels(Notices.RETURNED_ID))
    }

    @Test
    fun the_service_started_again_shows_its_own_and_only_that() {
        start()
        clear(Notices.SERVICE_ID)
        start()
        assertEquals(listOf(Notices.SERVICE_ID), shown())
    }

    @Test
    fun a_clear_that_comes_after_the_end_shows_nothing() {
        start()
        clear(Notices.SERVICE_ID)
        notice.stopped()
        assertNull(manager.getNotification(Notices.RETURNED_ID))
        notice.cleared(SyncStatus.Off, null)
        notice.hide()
        notice.show(SyncStatus.Off, null)
        assertNull(manager.getNotification(Notices.RETURNED_ID))
    }

    @Test
    fun hide_needs_no_unlocking_and_the_switches_still_do() {
        start()
        clear(Notices.SERVICE_ID)
        val actions = manager.getNotification(Notices.RETURNED_ID).actions
        assertEquals(listOf(false, true, true), actions.map { it.isAuthenticationRequired })
        assertTrue(manager.getNotification(Notices.RETURNED_ID).flags and Notification.FLAG_ONGOING_EVENT != 0)
    }

    @Test
    fun it_says_the_same_as_the_service_s_own() {
        start()
        val own = manager.getNotification(Notices.SERVICE_ID)
        clear(Notices.SERVICE_ID)
        val returned = manager.getNotification(Notices.RETURNED_ID)
        assertEquals(listOf("Sync off"), own.actions.map { it.title.toString() })
        for (part in listOf(Notification.EXTRA_TITLE, Notification.EXTRA_TEXT)) {
            assertEquals(own.extras.getCharSequence(part).toString(), returned.extras.getCharSequence(part).toString())
        }
        assertEquals(own.channelId, returned.channelId)
        assertTrue(returned.flags and Notification.FLAG_ONLY_ALERT_ONCE != 0)
    }

    @Test
    fun a_change_between_the_clearing_and_its_news_does_not_make_two() {
        start()
        app.getSystemService(NotificationManager::class.java).cancel(Notices.SERVICE_ID)
        notice.show(SyncStatus.Waiting, null)
        notice.cleared(SyncStatus.Waiting, null)
        assertEquals(listOf(Notices.SERVICE_ID), shown())
        clear(Notices.SERVICE_ID)
        assertEquals(listOf(Notices.RETURNED_ID), shown())
    }

    @Test
    fun news_of_a_clearing_from_before_a_new_start_does_not_make_two() {
        start()
        clear(Notices.SERVICE_ID)
        notice.stopped()
        start()
        notice.cleared(SyncStatus.Synced, true)
        assertEquals(listOf(Notices.SERVICE_ID), shown())
    }

    @Test
    fun one_left_by_a_process_that_android_ended_goes() {
        start()
        clear(Notices.SERVICE_ID)
        // A new process knows nothing of it; its first notice is the service's own.
        val next = SyncNotice(Notices(app))
        assertEquals(emptyList<Int>(), shown())
        notices.update(SyncStatus.Waiting)
        next.started()
        assertEquals(listOf(Notices.SERVICE_ID), shown())
    }

    @Test
    fun a_leftover_goes_when_its_audio_button_is_pressed() {
        // As in a new process: nothing has made the clipboard yet.
        notices.returned(SyncStatus.Synced, true)
        SwitchReceiver().onReceive(app, Intent(SwitchReceiver.AUDIO_OFF))
        assertEquals(emptyList<Int>(), shown())
        val service = Robolectric.buildService(ClipService::class.java).create().startCommand(0, 1)
        try {
            app.getSystemService(NotificationManager::class.java)
                .notify(Notices.SERVICE_ID, shadowOf(service.get()).lastForegroundNotification)
            SwitchReceiver().onReceive(app, Intent(SwitchReceiver.AUDIO_OFF))
            assertEquals(listOf(Notices.SERVICE_ID), shown())
            // One that stands for the running service is no leftover.
            app.getSystemService(NotificationManager::class.java).cancel(Notices.SERVICE_ID)
            SwitchReceiver().onReceive(app, Intent(SwitchReceiver.CLEARED))
            SwitchReceiver().onReceive(app, Intent(SwitchReceiver.AUDIO_ON))
            assertEquals(listOf(Notices.RETURNED_ID), shown())
        } finally {
            service.destroy()
        }
    }

    @Test
    fun without_permission_nothing_is_shown_until_it_is_there() {
        start()
        app.getSystemService(NotificationManager::class.java).cancel(Notices.SERVICE_ID)
        manager.setNotificationsEnabled(false)
        notice.cleared(SyncStatus.Synced, true)
        assertEquals(emptyList<Int>(), shown())
        manager.setNotificationsEnabled(true)
        notice.show(SyncStatus.Synced, true)
        assertEquals(listOf(Notices.RETURNED_ID), shown())
    }

    @Test
    fun the_service_the_receiver_and_the_switch_work_together() {
        val tether = app as TetherApp
        fun told(what: String) = SwitchReceiver().onReceive(app, Intent(what))
        fun cleared(id: Int) {
            app.getSystemService(NotificationManager::class.java).cancel(id)
            told(SwitchReceiver.CLEARED)
        }
        val service = Robolectric.buildService(ClipService::class.java).create().startCommand(0, 1)
        try {
            app.getSystemService(NotificationManager::class.java)
                .notify(Notices.SERVICE_ID, shadowOf(service.get()).lastForegroundNotification)
            cleared(Notices.SERVICE_ID)
            assertEquals(listOf(Notices.RETURNED_ID), shown())
            // The app comes to the front, which says it all again.
            tether.clipboard.appShown()
            assertEquals(listOf(Notices.RETURNED_ID), shown())
            told(SwitchReceiver.HIDE)
            tether.clipboard.appShown()
            told(SwitchReceiver.CLEARED)
            assertEquals(emptyList<Int>(), shown())
            assertTrue(tether.settings.prefs.value.sync)
            // Android starts the running service once more: its own is there again.
            service.startCommand(0, 2)
            cleared(Notices.SERVICE_ID)
            assertEquals(listOf(Notices.RETURNED_ID), shown())
        } finally {
            service.destroy()
        }
        assertEquals(emptyList<Int>(), shown())
        told(SwitchReceiver.CLEARED)
        assertEquals("nothing runs that it could stand for", emptyList<Int>(), shown())
    }

    @Test
    fun only_tether_itself_reaches_the_receiver() {
        val receiver = ComponentName(app, SwitchReceiver::class.java)
        assertFalse(app.packageManager.getReceiverInfo(receiver, 0).exported)
    }
}
