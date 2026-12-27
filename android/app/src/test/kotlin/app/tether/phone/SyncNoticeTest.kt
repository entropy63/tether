package app.tether.phone

import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationManager
import android.content.ComponentName
import android.content.Intent
import android.os.Looper
import android.view.View
import android.widget.FrameLayout
import app.tether.phone.clip.ClipService
import app.tether.phone.clip.Notices
import app.tether.phone.clip.SyncNotice
import app.tether.phone.clip.SyncStatus
import app.tether.phone.quick.SwitchReceiver
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import java.time.Duration

@RunWith(RobolectricTestRunner::class)
class SyncNoticeTest {
    private val app = RuntimeEnvironment.getApplication()
    private val manager = shadowOf(app.getSystemService(NotificationManager::class.java))
    private val notices = Notices(app)
    private val notice = SyncNotice(notices)

    /** As [ClipService] does it. */
    private fun start() {
        notices.update(SyncStatus.Synced, true)
        notice.started(SyncStatus.Synced, true)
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
        assertEquals(own.actions.map { it.title.toString() }, returned.actions.map { it.title.toString() })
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
        next.started(SyncStatus.Waiting, null)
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

    // Hide on the service's own notice.

    private val system = app.getSystemService(NotificationManager::class.java)
    private fun line(id: Int = Notices.SERVICE_ID) =
        manager.getNotification(id).extras.getCharSequence(Notification.EXTRA_TEXT).toString()
    private fun pass(seconds: Long) = shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(seconds))

    /** Hide, on a phone whose Android does not let an app take the notice of its service away. */
    private fun hideRefused() {
        val there = manager.getNotification(Notices.SERVICE_ID)
        notice.hide()
        system.notify(Notices.SERVICE_ID, there)
        pass(1)
    }

    @Test
    fun hide_is_there_from_the_start() {
        start()
        assertEquals(listOf("Hide", "Sync off", "Audio off"), labels(Notices.SERVICE_ID))
        assertEquals(listOf(false, true, true), manager.getNotification(Notices.SERVICE_ID).actions.map { it.isAuthenticationRequired })
    }

    @Test
    fun hidden_at_once_where_android_lets_it_go() {
        start()
        notice.hide()
        notice.show(SyncStatus.Waiting, null)
        assertEquals("not while it is being looked at", emptyList<Int>(), shown())
        pass(1)
        notice.show(SyncStatus.Synced, true)
        notice.cleared(SyncStatus.Synced, true)
        pass(120)
        assertEquals(emptyList<Int>(), shown())
        notice.stopped()
        start()
        assertEquals(listOf(Notices.SERVICE_ID), shown())
    }

    @Test
    fun where_android_does_not_the_next_clearing_hides_it() {
        start()
        hideRefused()
        assertEquals(listOf(Notices.SERVICE_ID), shown())
        assertEquals("Swipe away to hide it", line())
        clear(Notices.SERVICE_ID)
        assertEquals(emptyList<Int>(), shown())
        notice.show(SyncStatus.Waiting, null)
        pass(120)
        assertEquals(emptyList<Int>(), shown())
    }

    @Test
    fun not_cleared_within_a_minute_it_is_as_before() {
        start()
        hideRefused()
        pass(55)
        assertEquals("Swipe away to hide it", line())
        pass(6)
        assertEquals("Synced with the PC", line())
        clear(Notices.SERVICE_ID)
        assertEquals(listOf(Notices.RETURNED_ID), shown())
    }

    @Test
    fun hide_pressed_again_starts_the_minute_again() {
        start()
        hideRefused()
        pass(40)
        hideRefused()
        pass(40)
        assertEquals("Swipe away to hide it", line())
        pass(25)
        assertEquals("Synced with the PC", line())
    }

    @Test
    fun a_change_while_it_waits_for_the_swipe_keeps_the_line() {
        start()
        hideRefused()
        notice.show(SyncStatus.Waiting, null)
        assertEquals("Swipe away to hide it", line())
        assertEquals(listOf("Hide", "Sync off"), labels(Notices.SERVICE_ID))
        pass(61)
        assertEquals("Waiting for the PC", line())
    }

    /** Else the change would bring back what has just been swiped away. */
    @Test
    fun a_change_between_the_swipe_and_its_news_leaves_it_hidden() {
        start()
        hideRefused()
        system.cancel(Notices.SERVICE_ID)
        notice.show(SyncStatus.Waiting, null)
        assertEquals(emptyList<Int>(), shown())
        notice.cleared(SyncStatus.Waiting, null)
        assertEquals(emptyList<Int>(), shown())
    }

    // Android lets nobody swipe an ongoing notice away while the phone is locked.

    @Test
    fun hide_on_a_locked_phone_waits_for_the_unlocking_and_then_for_the_swipe() {
        start()
        notice.show(SyncStatus.Synced, true, locked = true)
        hideRefused()
        assertEquals("Unlock, then swipe away to hide it", line())
        pass(600)
        assertEquals("the minute does not run", "Unlock, then swipe away to hide it", line())
        notice.show(SyncStatus.Synced, true, locked = false)
        assertEquals("Swipe away to hide it", line())
        pass(55)
        clear(Notices.SERVICE_ID)
        assertEquals(emptyList<Int>(), shown())
        pass(120)
        assertEquals(emptyList<Int>(), shown())
    }

    @Test
    fun the_minute_starts_when_the_phone_is_unlocked() {
        start()
        notice.show(SyncStatus.Synced, true, locked = true)
        hideRefused()
        pass(600)
        notice.show(SyncStatus.Synced, true, locked = false)
        pass(40)
        notice.show(SyncStatus.Waiting, null, locked = false)
        assertEquals("Swipe away to hide it", line())
        pass(21)
        assertEquals("a change does not start it anew", "Waiting for the PC", line())
        clear(Notices.SERVICE_ID)
        assertEquals(listOf(Notices.RETURNED_ID), shown())
    }

    @Test
    fun locked_within_the_minute_it_waits_again() {
        start()
        hideRefused()
        pass(40)
        notice.show(SyncStatus.Synced, true, locked = true)
        pass(600)
        assertEquals("Unlock, then swipe away to hide it", line())
        notice.show(SyncStatus.Synced, true, locked = false)
        pass(55)
        assertEquals("Swipe away to hide it", line())
        pass(6)
        assertEquals("Synced with the PC", line())
    }

    /** One posted only just now was not in Android's list yet when the clearing was told. */
    private fun two() {
        start()
        val own = manager.getNotification(Notices.SERVICE_ID)
        clear(Notices.SERVICE_ID)
        system.notify(Notices.SERVICE_ID, own)
        assertEquals(listOf(Notices.SERVICE_ID, Notices.RETURNED_ID), shown())
    }

    @Test
    fun of_two_hide_takes_both() {
        two()
        notice.hide()
        pass(1)
        assertEquals(emptyList<Int>(), shown())
        notice.show(SyncStatus.Waiting, null)
        assertEquals(emptyList<Int>(), shown())
    }

    @Test
    fun of_two_the_service_s_own_asks_for_the_swipe_where_android_keeps_it() {
        two()
        hideRefused()
        assertEquals(listOf(Notices.SERVICE_ID), shown())
        assertEquals("Swipe away to hide it", line())
        clear(Notices.SERVICE_ID)
        assertEquals(emptyList<Int>(), shown())
    }

    @Test
    fun hide_works_on_the_service_s_own_that_came_back_after_hiding() {
        start()
        val own = manager.getNotification(Notices.SERVICE_ID)
        clear(Notices.SERVICE_ID)
        notice.hide()
        assertEquals(emptyList<Int>(), shown())
        system.notify(Notices.SERVICE_ID, own)
        hideRefused()
        assertEquals("Swipe away to hide it", line())
        notice.hide()
        pass(1)
        assertEquals(emptyList<Int>(), shown())
    }

    @Test
    fun a_new_start_ends_the_wait() {
        start()
        hideRefused()
        notice.stopped()
        start()
        assertEquals("Synced with the PC", line())
        val now = manager.getNotification(Notices.SERVICE_ID)
        pass(120)
        assertSame("nothing of the old one is left", now, manager.getNotification(Notices.SERVICE_ID))
    }

    @Test
    fun it_is_posted_again_only_when_something_shown_has_changed() {
        start()
        fun posted(id: Int, act: () -> Unit): Boolean {
            val before = manager.getNotification(id)
            act()
            return manager.getNotification(id) !== before
        }
        val own = Notices.SERVICE_ID
        assertFalse(posted(own) { notice.show(SyncStatus.Synced, true) })
        assertTrue(posted(own) { notice.show(SyncStatus.Synced, false) })
        assertTrue(posted(own) { notice.show(SyncStatus.Synced, false, locked = true) })
        // Behind the lock the sound has no icon, but its labelled button says the other thing.
        assertTrue(posted(own) { notice.show(SyncStatus.Synced, true, locked = true) })
        assertFalse(posted(own) { notice.show(SyncStatus.Synced, true, locked = true) })
        assertTrue(posted(own) { notice.show(SyncStatus.Waiting, true) })
        // Not connected, the sound is not on it.
        assertFalse(posted(own) { notice.show(SyncStatus.Waiting, false) })
        clear(own)
        assertFalse(posted(Notices.RETURNED_ID) { notice.show(SyncStatus.Synced, true) })
        assertTrue(posted(Notices.RETURNED_ID) { notice.show(SyncStatus.Waiting, null) })
    }

    @Test
    fun the_running_service_follows_the_lock_without_being_asked() {
        val keyguard = shadowOf(app.getSystemService(KeyguardManager::class.java))
        val service = Robolectric.buildService(ClipService::class.java).create().startCommand(0, 1)
        try {
            system.notify(Notices.SERVICE_ID, shadowOf(service.get()).lastForegroundNotification)
            fun syncShown(): Boolean {
                shadowOf(Looper.getMainLooper()).idle()
                val views = manager.getNotification(Notices.SERVICE_ID).contentView.apply(app, FrameLayout(app))
                return views.findViewById<View>(R.id.notice_sync).visibility == View.VISIBLE
            }
            assertTrue(syncShown())
            keyguard.setIsDeviceLocked(true)
            app.sendBroadcast(Intent(Intent.ACTION_SCREEN_OFF))
            assertFalse(syncShown())
            keyguard.setIsDeviceLocked(false)
            app.sendBroadcast(Intent(Intent.ACTION_USER_PRESENT))
            assertTrue(syncShown())
            // Locked only some seconds after the screen went off.
            app.sendBroadcast(Intent(Intent.ACTION_SCREEN_OFF))
            assertTrue(syncShown())
            keyguard.setIsDeviceLocked(true)
            app.sendBroadcast(Intent(Intent.ACTION_SCREEN_ON))
            assertFalse(syncShown())
        } finally {
            keyguard.setIsDeviceLocked(false)
            service.destroy()
        }
    }

    @Test
    fun only_tether_itself_reaches_the_receiver() {
        val receiver = ComponentName(app, SwitchReceiver::class.java)
        assertFalse(app.packageManager.getReceiverInfo(receiver, 0).exported)
    }
}
