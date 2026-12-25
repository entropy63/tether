package app.tether.copyprobe

import android.accessibilityservice.AccessibilityService
import android.app.KeyguardManager
import android.content.ClipboardManager
import android.content.Context
import android.graphics.PixelFormat
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.View
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * On a signal from the system interface, takes the focus for a moment with a one-pixel
 * window of its own, which Android needs before it hands over the clipboard. It needs
 * neither log access nor "appear on top".
 */
class CopyNoticer : AccessibilityService() {
    private val main = Handler(Looper.getMainLooper())
    private val results by lazy { Results(this) }
    private val copies by lazy { Copies(results.lastStamp) }
    private var window: View? = null
    private var askedAt = 0L

    override fun onServiceConnected() {
        // Shows after a restart that Android brought the service back by itself.
        results.add("${time()}  service started, ${SystemClock.elapsedRealtime() / 1000} s after the phone did")
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent) {
        val signal = signalOf(
            event.eventType == AccessibilityEvent.TYPE_NOTIFICATION_STATE_CHANGED,
            event.eventType == AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED,
            event.className,
        ) ?: return
        if (getSystemService(KeyguardManager::class.java).isKeyguardLocked) return
        look(signal, event.className?.toString()?.substringAfterLast('.') ?: "?")
    }

    private fun look(signal: Signal, from: String) {
        val now = SystemClock.elapsedRealtime()
        if (window != null || now - askedAt < GAP_MS) return
        askedAt = now
        val view = object : View(this) {
            override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
                if (hasWindowFocus) {
                    read(signal, from, SystemClock.elapsedRealtime() - now)
                    close()
                }
            }
        }
        val params = WindowManager.LayoutParams(
            1, 1,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            // Focusable, so no FLAG_NOT_FOCUSABLE; the keyboard of the app in front stays.
            WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or WindowManager.LayoutParams.FLAG_ALT_FOCUSABLE_IM,
            PixelFormat.TRANSLUCENT,
        )
        runCatching { getSystemService(WindowManager::class.java).addView(view, params) }
            .onSuccess {
                window = view
                main.postDelayed(::giveUp, GIVE_UP_MS)
            }
            .onFailure { results.add("${time()}  could not open the window ($signal $from)") }
    }

    private fun read(signal: Signal, from: String, took: Long) {
        val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        // The description first: looking at it shows no "pasted from clipboard" message.
        val stamp = clipboard.primaryClipDescription?.timestamp ?: return
        if (!copies.isNew(stamp, System.currentTimeMillis())) return
        val length = clipboard.primaryClip?.getItemAt(0)?.coerceToText(this)?.length
        results.lastStamp = stamp
        results.add(
            "${time()}  noticed by $signal $from, " +
                (length?.let { "read $it characters" } ?: "could NOT read") + " after $took ms",
        )
    }

    private fun giveUp() {
        if (window == null) return
        results.add("${time()}  the window never got the focus")
        close()
    }

    private fun close() {
        main.removeCallbacksAndMessages(null)
        window?.let { runCatching { getSystemService(WindowManager::class.java).removeView(it) } }
        window = null
    }

    override fun onInterrupt() {}

    override fun onDestroy() {
        close()
        super.onDestroy()
    }

    private fun time() = SimpleDateFormat("HH:mm:ss", Locale.UK).format(Date())

    private companion object {
        const val GAP_MS = 300L
        const val GIVE_UP_MS = 1_500L
    }
}
