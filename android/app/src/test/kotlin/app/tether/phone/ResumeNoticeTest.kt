package app.tether.phone

import android.app.NotificationManager
import android.content.Intent
import app.tether.phone.clip.Notices
import app.tether.phone.clip.SyncStatus
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf

@RunWith(RobolectricTestRunner::class)
class ResumeNoticeTest {
    private val app = RuntimeEnvironment.getApplication()

    private fun tapped() = app.getSystemService(NotificationManager::class.java)
        .let { shadowOf(it).allNotifications.last().contentIntent }
        .let { shadowOf(it).savedIntent }

    @Test
    fun only_the_resume_notice_asks_for_the_log_when_tapped() {
        val notices = Notices(app)
        notices.update(SyncStatus.Synced)
        assertFalse(Notices.asksToResume(tapped()))
        notices.resume()
        val tap = tapped()
        assertTrue(Notices.asksToResume(tap))
        // Coming back from recents is not another tap.
        assertFalse(Notices.asksToResume(Intent(tap).addFlags(Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY)))
    }
}
