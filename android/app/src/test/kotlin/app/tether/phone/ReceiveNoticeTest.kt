package app.tether.phone

import android.app.Notification
import android.app.NotificationManager
import app.tether.phone.clip.Notices
import app.tether.phone.quick.SwitchReceiver
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf

@RunWith(RobolectricTestRunner::class)
class ReceiveNoticeTest {
    private val app = RuntimeEnvironment.getApplication()
    private val manager = app.getSystemService(NotificationManager::class.java)

    private fun Notification.title() = extras.getCharSequence(Notification.EXTRA_TITLE).toString()

    @Test
    fun a_file_on_its_way_shows_how_far_it_is_and_can_be_cancelled() {
        val notices = Notices(app)
        notices.incoming("item", 40, failed = false)
        val shown = shadowOf(manager).allNotifications.single()
        assertEquals("Receiving a file from your PC", shown.title())
        assertEquals(40, shown.extras.getInt(Notification.EXTRA_PROGRESS))
        val cancel = shadowOf(shown.actions.single().actionIntent).savedIntent
        assertEquals(SwitchReceiver.CANCEL_FILE, cancel.action)
        assertEquals("item", cancel.getStringExtra(SwitchReceiver.EXTRA_ID))
        assertEquals(SwitchReceiver::class.java.name, cancel.component?.className)
        notices.cancelIncoming("item")
        assertEquals(0, shadowOf(manager).allNotifications.size)
    }

    @Test
    fun when_it_has_arrived_the_notice_says_where_without_naming_it() {
        val notices = Notices(app)
        notices.incoming("item", 100, failed = false)
        notices.received("item", saved = true)
        val shown = shadowOf(manager).allNotifications.single()
        assertEquals("A file from your PC is in Download/Tether", shown.title())
        assertNull(shown.actions)
    }
}
