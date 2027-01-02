package app.tether.phone.widget

import android.app.KeyguardManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.widget.Toast
import app.tether.phone.TetherApp
import app.tether.phone.link.OnceResult
import app.tether.phone.pcOf
import app.tether.phone.ui.ThisDevice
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
        // A small widget has its own line; the large one has one for all its buttons.
        val widget = widgetOf(intent)
        // Settled before anything is sent: a press never goes to another PC than the widget showed.
        val pc = app.pcs.find(pcOf(intent))
        fun say(note: String?) =
            if (widget == null) TetherWidget.update(app, note, pc) else SmallWidgets.update(app, widget, note)
        if (lockedOut(context)) return say(if (widget == null) "Unlock the ${ThisDevice.word} first" else "Unlock first")
        say(if (widget == null) "Sending…" else "Sending")
        val pending = goAsync()
        finishWithin(app.scope, BROADCAST_MS, pending::finish) {
            val name = pc?.name() ?: "the PC"
            var note: String? = "That did not work"
            try {
                val result = when {
                    pc == null -> OnceResult.NotPaired
                    button == WidgetButton.Wake -> pc.repository.wakeOnce()
                    else -> pc.repository.once { WidgetButtons.command(button, it) }
                }
                widgetMessage(button, result, name)?.let { Toast.makeText(app, it, Toast.LENGTH_SHORT).show() }
                note = if (widget == null) widgetNote(button, result) else smallNote(button, result)
                if (widget != null && result == OnceResult.Done) {
                    // A small widget says it worked for a moment, then is itself again.
                    say(note ?: "Done")
                    delay(SHOWN_MS)
                    note = null
                }
            } finally {
                say(note)
            }
        }
    }

    private companion object {
        /** A broadcast may take 10 s before Android closes the app. */
        const val BROADCAST_MS = 8_000L
        const val SHOWN_MS = 1_800L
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
    Toast.makeText(context.applicationContext, "Unlock the ${ThisDevice.word} first", Toast.LENGTH_SHORT).show()
    return true
}

fun buttonOf(intent: Intent): WidgetButton? =
    intent.getStringExtra(EXTRA_BUTTON)?.let { name -> WidgetButton.entries.firstOrNull { it.name == name } }

/** What the toast says, or nothing when the widget itself shows the outcome. */
fun widgetMessage(button: WidgetButton, result: OnceResult, pc: String): String? = when (result) {
    OnceResult.Done -> if (button == WidgetButton.Wake) "Wake signal sent to $pc" else null
    OnceResult.NotPaired -> "Open Tether to pair"
    OnceResult.NoNetwork -> "No network"
    OnceResult.NoAway -> "Not on your home Wi-Fi, and no away address for $pc"
    OnceResult.NotHome -> "Wake only works on your home Wi-Fi. Settings can add another computer for it."
    OnceResult.NoHelper -> "Your other computer can't be reached. Is Tailscale on?"
    OnceResult.NoPermission -> "Open Tether to allow local network access"
    OnceResult.Forgotten -> "$pc no longer knows this ${ThisDevice.word}"
    OnceResult.CannotDo -> "$pc can't do that"
    OnceResult.Unreachable -> "Can't reach $pc"
}

/** The same in the few words the widget has room for; nothing when its status says it. */
fun widgetNote(button: WidgetButton, result: OnceResult): String? = when (result) {
    OnceResult.Done -> if (button == WidgetButton.Wake) "Wake sent" else null
    OnceResult.NotPaired -> "Open Tether to pair"
    OnceResult.NoNetwork -> "No network"
    OnceResult.NoAway -> "Not at home"
    OnceResult.NotHome -> "Wake: home only"
    OnceResult.NoHelper -> "Other PC: no answer"
    OnceResult.NoPermission -> "Open Tether"
    OnceResult.Forgotten -> "Pair again"
    OnceResult.CannotDo -> "PC can't do that"
    OnceResult.Unreachable -> "Can't reach PC"
}

/** For a small widget, whose line is much shorter. */
fun smallNote(button: WidgetButton, result: OnceResult): String? = when (result) {
    OnceResult.NotPaired -> "Pair first"
    OnceResult.CannotDo -> "Can't do that"
    OnceResult.Unreachable, OnceResult.NoHelper -> "No answer"
    else -> widgetNote(button, result)
}
