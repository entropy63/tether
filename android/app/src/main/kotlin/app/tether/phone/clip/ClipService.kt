package app.tether.phone.clip

import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import app.tether.phone.TetherApp

/**
 * Runs only while the sync switch is on. It keeps the app's process there for the
 * clipboard watcher and the link to the PC; the work itself is in [ClipboardEngine].
 */
class ClipService : Service() {
    private val app get() = application as TetherApp
    private val engine get() = app.clipboard as? ClipboardEngine

    override fun onBind(intent: Intent?) = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val engine = engine ?: return stop(startId)
        // Android demands this first, even from a service that stops right after.
        try {
            val notification = engine.serviceNotification()
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                startForeground(Notices.SERVICE_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
            } else {
                startForeground(Notices.SERVICE_ID, notification)
            }
        } catch (e: RuntimeException) {
            // Not allowed to run in the background just now; the next look at the app starts it.
            return stop(startId)
        }
        if (!app.settings.prefs.value.sync) return stop(startId)
        // Android starts the service again after killing the app, also in mid-ring.
        app.ringer.restore()
        engine.serviceStarted()
        return START_STICKY
    }

    private fun stop(startId: Int): Int {
        stopSelf(startId)
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        engine?.serviceStopped()
    }

    companion object {
        /** Android refuses this from the background except at boot and the like. */
        fun start(context: Context): Boolean = try {
            context.startForegroundService(Intent(context, ClipService::class.java))
            true
        } catch (e: RuntimeException) {
            // Then the next look at the app starts it.
            false
        }
    }
}
