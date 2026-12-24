package app.tether.phone.widget

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.widget.Toast
import app.tether.phone.TetherApp
import app.tether.phone.link.Answers
import app.tether.phone.link.OnceResult
import kotlinx.coroutines.launch

/** A widget tap: one short connection, the action, a redraw, done. Not exported. */
class WidgetActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val button = buttonOf(intent) ?: return
        val app = context.applicationContext as TetherApp
        val pending = goAsync()
        app.scope.launch {
            try {
                val name = app.store.record()?.let(Answers::pcName) ?: "the PC"
                val result = if (button == WidgetButton.Wake) {
                    app.repository.wakeOnce()
                } else {
                    app.repository.once { WidgetButtons.command(button, it) }
                }
                widgetMessage(button, result, name)?.let { Toast.makeText(app, it, Toast.LENGTH_SHORT).show() }
                TetherWidget.update(app)
            } finally {
                pending.finish()
            }
        }
    }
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
