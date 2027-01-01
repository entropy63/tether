package app.tether.phone.clip

import android.accessibilityservice.AccessibilityService
import android.app.KeyguardManager
import android.content.ClipboardManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.PixelFormat
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import android.view.View
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import app.tether.phone.TetherApp

/** What [CopyNoticer] needs of the clipboard sync. */
interface NoticedCopies {
    /** Sync is on and running, so a copy would go somewhere. */
    val listening: Boolean
    fun readClipboard(explicit: Boolean, byWindow: Boolean = false, release: () -> Unit = {}): Read
    fun windowOpened()
    /** The person turned the accessibility service on or off. */
    fun noticerChanged()
}

/**
 * Whether an event of Android's own system interface may mean that something was copied:
 * its "Copied" message, or the clipboard's own preview. Nothing else opens a window.
 */
fun meansCopy(type: Int, className: CharSequence?): Boolean {
    val name = className?.toString() ?: return false
    return when (type) {
        AccessibilityEvent.TYPE_NOTIFICATION_STATE_CHANGED -> "Toast" in name
        AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED -> name.contains("Clipboard", ignoreCase = true)
        else -> false
    }
}

/** A clip set longer ago than this was not copied just now. */
const val FRESH_MS = 5_000L

/**
 * Notices a copy without the log: on a signal from the system interface it takes the
 * focus for a moment with a one-pixel window of its own, which Android needs before it
 * hands over the clipboard. It cannot see other apps' screens (see
 * res/xml/copy_noticer.xml), and it reads nothing of the events but their kind.
 */
class CopyNoticer : AccessibilityService() {
    private val main = Handler(Looper.getMainLooper())
    /** None while Tether is stopped in the background: Android keeps this bound, and it does nothing. */
    internal var copies: () -> NoticedCopies? = {
        val app = application as TetherApp
        if (app.settings.prefs.value.stopped) null else app.clipboard as? NoticedCopies
    }
    private var window: View? = null
    private var askedAt: Long? = null
    /** The stamp Android put on the last clip read from here. */
    private var last = 0L

    override fun onServiceConnected() {
        copies()?.noticerChanged()
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent) {
        if (!meansCopy(event.eventType, event.className)) return
        if (getSystemService(KeyguardManager::class.java).isKeyguardLocked) return
        if (copies()?.listening != true) return
        look()
    }

    private fun look() {
        val now = SystemClock.elapsedRealtime()
        if (window != null || askedAt?.let { now - it < GAP_MS } == true) return
        askedAt = now
        val view = object : View(this) {
            override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
                super.onWindowFocusChanged(hasWindowFocus)
                if (hasWindowFocus) read(this)
            }
        }
        // Focusable, or there is no clipboard; touches go to the app underneath, and the
        // keyboard stays where it is.
        val params = WindowManager.LayoutParams(
            1, 1,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or WindowManager.LayoutParams.FLAG_ALT_FOCUSABLE_IM,
            PixelFormat.TRANSLUCENT,
        )
        if (runCatching { getSystemService(WindowManager::class.java).addView(view, params) }.isSuccess) {
            window = view
            main.postDelayed(::close, GIVE_UP_MS)
        }
    }

    private fun read(view: View) {
        if (view !== window) return
        val copies = copies() ?: return close()
        copies.windowOpened()
        // The description first: looking at it shows no "pasted from clipboard" message.
        val stamp = getSystemService(ClipboardManager::class.java).primaryClipDescription?.timestamp
            ?: return close()
        // A clip with no stamp is left to the sync, which compares what is in it.
        if (stamp != 0L && (stamp == last || System.currentTimeMillis() - stamp > FRESH_MS)) return close()
        when (copies.readClipboard(explicit = false, byWindow = true, release = ::close)) {
            // The window stays until what was copied has been taken in.
            Read.Taken -> last = stamp
            Read.Nothing -> {
                last = stamp
                close()
            }
            Read.Unreadable -> close()
        }
    }

    private fun close() {
        main.removeCallbacksAndMessages(null)
        window?.let { runCatching { getSystemService(WindowManager::class.java).removeView(it) } }
        window = null
    }

    override fun onInterrupt() {}

    override fun onUnbind(intent: Intent?): Boolean {
        close()
        copies()?.noticerChanged()
        return super.onUnbind(intent)
    }

    override fun onDestroy() {
        close()
        super.onDestroy()
    }

    companion object {
        private const val GAP_MS = 300L
        private const val GIVE_UP_MS = 1_500L

        /** Whether the person has turned it on under Accessibility. */
        fun enabled(context: Context): Boolean =
            Settings.Secure.getString(context.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES)
                .orEmpty().split(':')
                .any { ComponentName.unflattenFromString(it) == ComponentName(context, CopyNoticer::class.java) }
    }
}
