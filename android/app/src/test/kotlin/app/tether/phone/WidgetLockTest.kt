package app.tether.phone

import android.app.KeyguardManager
import android.content.Intent
import android.os.Looper
import app.tether.phone.widget.ConfirmActivity
import app.tether.phone.widget.EXTRA_BUTTON
import app.tether.phone.widget.WidgetButton
import app.tether.phone.widget.actionIntent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowToast

/** On a locked phone the widget does nothing but say so. */
@RunWith(RobolectricTestRunner::class)
class WidgetLockTest {
    private val app get() = RuntimeEnvironment.getApplication() as TetherApp

    private fun locked(value: Boolean) =
        shadowOf(app.getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(value)

    private fun tap(button: WidgetButton): String? {
        ShadowToast.reset()
        app.sendBroadcast(actionIntent(app, button))
        // The work behind a tap runs off the main thread, so give it a moment.
        repeat(200) {
            shadowOf(Looper.getMainLooper()).idle()
            ShadowToast.getTextOfLatestToast()?.let { return it }
            Thread.sleep(10)
        }
        return null
    }

    @Test
    fun every_button_asks_to_unlock_first() {
        locked(true)
        WidgetButton.entries.forEach { assertEquals(it.name, "Unlock the phone first", tap(it)) }
    }

    @Test
    fun unlocked_it_goes_on() {
        locked(false)
        // Nothing is paired here, which is as far as it can get without a PC.
        assertEquals("Open Tether to pair", tap(WidgetButton.Sleep))
    }

    @Test
    fun the_question_for_shut_down_does_not_open_when_locked() {
        locked(true)
        val intent = Intent(app, ConfirmActivity::class.java).putExtra(EXTRA_BUTTON, WidgetButton.ShutDown.name)
        val activity = Robolectric.buildActivity(ConfirmActivity::class.java, intent).create().get()
        assertTrue(activity.isFinishing)
    }
}
