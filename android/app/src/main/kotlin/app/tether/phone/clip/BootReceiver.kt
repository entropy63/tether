package app.tether.phone.clip

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import app.tether.phone.TetherApp

/** After a restart or an update of the app, sync goes on without the app being opened, unless Tether is stopped. */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED && intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        val app = context.applicationContext as TetherApp
        // A restart while the phone was ringing left the alarm volume at the top.
        app.ringer.restore()
        if (app.settings.prefs.value.sync) ClipService.start(app)
        app.camera.booted()
    }
}
