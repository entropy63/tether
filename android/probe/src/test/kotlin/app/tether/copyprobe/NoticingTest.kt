package app.tether.copyprobe

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class NoticingTest {
    @Test
    fun a_system_toast_or_window_is_a_signal_and_nothing_else_is() {
        assertEquals(Signal.Toast, signalOf(true, false, "android.widget.Toast"))
        assertNull(signalOf(true, false, "android.app.Notification"))
        assertEquals(Signal.Window, signalOf(false, true, "android.widget.FrameLayout"))
        assertNull(signalOf(false, false, "android.widget.Toast"))
    }

    @Test
    fun one_copy_counts_once_and_an_old_clip_never() {
        val copies = Copies()
        assertTrue(copies.isNew(stamp = 1_000, now = 1_200))
        assertFalse(copies.isNew(stamp = 1_000, now = 1_300))
        assertFalse(copies.isNew(stamp = 2_000, now = 9_000))
        assertTrue(copies.isNew(stamp = 9_000, now = 9_100))
    }
}
