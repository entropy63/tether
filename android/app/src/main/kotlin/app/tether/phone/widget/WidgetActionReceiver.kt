package app.tether.phone.widget

import android.app.KeyguardManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.widget.Toast
import app.tether.phone.TetherApp
import app.tether.phone.link.Answers
import app.tether.phone.link.OnceResult
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.util.concurrent.atomic.AtomicBoolean

/** A widget tap: one short connection, the action, a redraw, done. Not exported. */
class WidgetActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val button = buttonOf(intent) ?: return
        val app = context.applicationContext as TetherApp
        // Android hides a closed app's messages when its notifications are off, so
        // everything a tap comes to is also written on the widget itself.
        if (lockedOut(context)) return TetherWidget.update(app, "Unlock the phone first")
        TetherWidget.update(app, "Sending…")
        val pending = goAsync()
        finishWithin(app.scope, BROADCAST_MS, pending::finish) {
            val name = app.store.record()?.let(Answers::pcName) ?: "the PC"
            var note: String? = "That did not work"
            try {
                val result = if (button == WidgetButton.Wake) {
                    app.repository.wakeOnce()
                } else {
                    app.repository.once { WidgetButtons.command(button, it) }
                }
                widgetMessage(button, result, name)?.let { Toast.makeText(app, it, Toast.LENGTH_SHORT).show() }
                note = widgetNote(button, result)
            } finally {
                TetherWidget.update(app, note)
            }
        }
    }

    private companion object {
        /** A broadcast may take 10 s before Android closes the app. */
        const val BROADCAST_MS = 8_000L
    }
}

/**
 * Do [work] and call [finish] once: when it ends, or after [millis] if it is still going.
 * The work itself goes on either way.
 */
fun finishWithin(scope: CoroutineScope, millis: Long, finish: () -> Unit, work: suspend () -> Unit) {
    val done = AtomicBoolean()
    val once = { if (done.compareAndSet(false, true)) finish() }
    val limit = scope.launch {
        delay(millis)
        once()
    }
    scope.launch {
        try {
            work()
        } finally {
            limit.cancel()
            once()
        }
    }
}

/** Nothing on the widget works on a locked phone; says so when that is the case. */
fun lockedOut(context: Context): Boolean {
    if (context.getSystemService(KeyguardManager::class.java)?.isDeviceLocked != true) return false
    Toast.makeText(context.applicationContext, "Unlock the phone first", Toast.LENGTH_SHORT).show()
    return true
}

fun buttonOf(intent: Intent): WidgetButton? =
    intent.getStringExtra(EXTRA_BUTTON)?.let { name -> WidgetButton.entries.firstOrNull { it.name == name } }

/** What the toast says, or nothing when the widget itself shows the outcome. */
fun widgetMessage(button: WidgetButton, result: OnceResult, pc: String): String? = when (result) {
    OnceResult.Done -> if (button == WidgetButton.Wake) "Wake signal sent to $pc" else null
    OnceResult.NotPaired -> "Open Tether to pair"
    OnceResult.NoWifi -> "Not on Wi-Fi"
    OnceResult.NoPermission -> "Open Tether to allow local network access"
    OnceResult.Forgotten -> "$pc no longer knows this phone"
    OnceResult.CannotDo -> "$pc can't do that"
    OnceResult.Unreachable -> "Can't reach $pc"
}

/** The same in the few words the widget has room for; nothing when its status says it. */
fun widgetNote(button: WidgetButton, result: OnceResult): String? = when (result) {
    OnceResult.Done -> if (button == WidgetButton.Wake) "Wake sent" else null
    OnceResult.NotPaired -> "Open Tether to pair"
    OnceResult.NoWifi -> "Not on Wi-Fi"
    OnceResult.NoPermission -> "Open Tether"
    OnceResult.Forgotten -> "Pair again"
    OnceResult.CannotDo -> "PC can't do that"
    OnceResult.Unreachable -> "Can't reach PC"
}
