package app.tether.phone.clip

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import app.tether.phone.TetherApp

/** After a restart, sync goes on without the app being opened. */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED) return
        val app = context.applicationContext as TetherApp
        if (app.settings.prefs.value.sync) ClipService.start(app)
    }
}
