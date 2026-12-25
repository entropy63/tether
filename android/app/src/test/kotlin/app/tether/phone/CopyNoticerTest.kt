package app.tether.phone

import android.app.KeyguardManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.ComponentName
import android.os.Looper
import android.provider.Settings
import android.view.View
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import app.tether.phone.clip.CopyNoticer
import app.tether.phone.clip.NoticedCopies
import app.tether.phone.clip.Read
import app.tether.phone.clip.meansCopy
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadow.api.Shadow
import org.robolectric.shadows.ShadowWindowManagerImpl
import org.robolectric.util.ReflectionHelpers
import org.xmlpull.v1.XmlPullParser
import java.time.Duration

/** Noticing a copy through the accessibility service, with no log access. */
@RunWith(RobolectricTestRunner::class)
class CopyNoticerTest {
    private val app get() = RuntimeEnvironment.getApplication() as TetherApp

    private class Sync(override var listening: Boolean = true) : NoticedCopies {
        var reads = 0
        var changes = 0
        override fun readClipboard(explicit: Boolean, byWindow: Boolean, release: () -> Unit): Read {
            reads++
            release()
            return Read.Taken
        }
        override fun windowOpened() {}
        override fun noticerChanged() {
            changes++
        }
    }

    private val sync = Sync()
    private val noticer by lazy {
        Robolectric.buildService(CopyNoticer::class.java).create().get().also { it.copies = { sync } }
    }

    private fun windows(): List<View> = Shadow.extract<ShadowWindowManagerImpl>(
        noticer.getSystemService(WindowManager::class.java),
    ).views

    private fun toast() = AccessibilityEvent(AccessibilityEvent.TYPE_NOTIFICATION_STATE_CHANGED).apply {
        className = "android.widget.Toast\$TN"
        packageName = "com.android.systemui"
    }

    /** [at]: the stamp Android puts on a clip when it is set. */
    private fun copy(text: String, at: Long = 0) {
        val clipboard = app.getSystemService(ClipboardManager::class.java)
        clipboard.setPrimaryClip(ClipData.newPlainText("a", text))
        // The stand-in stamps it with the time since start; Android uses the clock.
        ReflectionHelpers.setField(clipboard.primaryClipDescription, "mTimeStamp", at)
    }

    /** A copy's signal, and the focus that the one-pixel window then gets. */
    private fun signal() {
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(1))
        noticer.onAccessibilityEvent(toast())
        windows().lastOrNull()?.dispatchWindowFocusChanged(true)
        shadowOf(Looper.getMainLooper()).idle()
    }

    @Test
    fun only_android_saying_something_was_copied_counts() {
        val toast = AccessibilityEvent.TYPE_NOTIFICATION_STATE_CHANGED
        val window = AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED
        assertTrue(meansCopy(toast, "android.widget.Toast\$TN"))
        assertFalse(meansCopy(toast, "android.app.Notification"))
        assertTrue(meansCopy(window, "com.android.systemui.clipboardoverlay.ClipboardOverlayWindow"))
        // The shade or the volume panel must not have the focus taken from them.
        assertFalse(meansCopy(window, "android.widget.FrameLayout"))
        assertFalse(meansCopy(AccessibilityEvent.TYPE_VIEW_CLICKED, "android.widget.Toast"))
        assertFalse(meansCopy(toast, null))
    }

    @Test
    fun a_fresh_copy_is_read_once_and_the_window_goes() {
        copy("one", at = System.currentTimeMillis())
        signal()
        assertEquals(1, sync.reads)
        assertEquals(emptyList<View>(), windows())
        // Another message about the same clip is not another copy.
        signal()
        assertEquals(1, sync.reads)
        assertEquals(emptyList<View>(), windows())
    }

    @Test
    fun an_old_clip_is_left_alone() {
        copy("from before", at = System.currentTimeMillis() - 60_000)
        signal()
        assertEquals(0, sync.reads)
        assertEquals(emptyList<View>(), windows())
    }

    @Test
    fun nothing_opens_while_sync_is_off_or_the_phone_is_locked() {
        copy("one")
        sync.listening = false
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(1))
        noticer.onAccessibilityEvent(toast())
        assertEquals(emptyList<View>(), windows())
        sync.listening = true
        shadowOf(app.getSystemService(KeyguardManager::class.java)).setKeyguardLocked(true)
        noticer.onAccessibilityEvent(toast())
        assertEquals(emptyList<View>(), windows())
        assertEquals(0, sync.reads)
    }

    @Test
    fun a_window_that_never_gets_the_focus_is_taken_away() {
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(1))
        noticer.onAccessibilityEvent(toast())
        assertEquals(1, windows().size)
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(2))
        assertEquals(emptyList<View>(), windows())
    }

    @Test
    fun turning_it_on_is_seen() {
        assertFalse(CopyNoticer.enabled(app))
        Settings.Secure.putString(
            app.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES,
            "other/.Service:" + ComponentName(app, CopyNoticer::class.java).flattenToString(),
        )
        assertTrue(CopyNoticer.enabled(app))
    }

    @Test
    fun it_hears_only_the_system_and_cannot_look_into_windows() {
        val info = app.packageManager.getServiceInfo(ComponentName(app, CopyNoticer::class.java), 0)
        assertFalse(info.exported)
        assertEquals("android.permission.BIND_ACCESSIBILITY_SERVICE", info.permission)
        val parser = app.resources.getXml(R.xml.copy_noticer)
        while (parser.next() != XmlPullParser.START_TAG) continue
        val android = "http://schemas.android.com/apk/res/android"
        assertEquals("com.android.systemui", parser.getAttributeValue(android, "packageNames"))
        assertFalse(parser.getAttributeBooleanValue(android, "canRetrieveWindowContent", true))
    }
}
