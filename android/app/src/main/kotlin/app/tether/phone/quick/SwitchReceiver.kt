package app.tether.phone.quick

import android.app.KeyguardManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.widget.Toast
import app.tether.phone.TetherApp
import app.tether.phone.clip.Notices
import app.tether.phone.pcOf
import app.tether.phone.ui.sayStopped
import kotlinx.coroutines.launch

/** The buttons on Tether's notification, and its clearing. Not exported: only that notification reaches it. */
class SwitchReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val app = context.applicationContext as TetherApp
        val notices = Notices(context)
        // Made by any press: its start takes away a notice left by a process that Android ended.
        val clipboard = app.clipboard
        // For a labelled button Android has the phone unlocked first; for an icon it does not. Those
        // go when the phone is locked, but one can still be there for a moment.
        if (intent.getBooleanExtra(EXTRA_ICON, false) &&
            context.getSystemService(KeyguardManager::class.java).isDeviceLocked
        ) return
        if (app.settings.prefs.value.stopped) {
            // One that was left over, or pressed at that moment.
            notices.cancelSyncOff()
            if (intent.action != CLEARED && intent.action != HIDE) sayStopped(app)
            return
        }
        when (intent.action) {
            CANCEL_FILE -> intent.getStringExtra(EXTRA_ID)?.let(clipboard::cancelTransfer)
            CLEARED -> clipboard.noticeCleared()
            HIDE -> clipboard.hideNotice()
            SYNC_ON -> app.switches.setSync(true)
            SYNC_OFF -> {
                app.switches.setSync(false)
                // The running notification goes with the service; this one keeps the way back.
                notices.syncOff(app.audioOn())
            }
            AUDIO_ON, AUDIO_OFF -> {
                // The PC that the button spoke of.
                val pc = app.pcs.find(pcOf(intent))
                val pending = goAsync()
                app.scope.launch {
                    try {
                        val now = if (pc == null) Audio.Away else app.switches.audio(intent.action == AUDIO_ON, pc.id)
                        if (now == Audio.Away) {
                            Toast.makeText(app, "Cannot reach the PC", Toast.LENGTH_SHORT).show()
                        }
                        // While sync runs, its own notification follows what the PC says.
                        if (!app.switches.syncOn()) notices.syncOff(app.audioOn())
                    } finally {
                        pending?.finish()
                    }
                }
            }
        }
    }

    companion object {
        const val SYNC_ON = "app.tether.phone.SYNC_ON"
        const val SYNC_OFF = "app.tether.phone.SYNC_OFF"
        const val AUDIO_ON = "app.tether.phone.AUDIO_ON"
        const val AUDIO_OFF = "app.tether.phone.AUDIO_OFF"
        const val CANCEL_FILE = "app.tether.phone.CANCEL_FILE"
        const val CLEARED = "app.tether.phone.NOTICE_CLEARED"
        const val HIDE = "app.tether.phone.HIDE_NOTICE"
        const val EXTRA_ID = "id"
        /** Whether one of the icons of the folded notice was pressed. Not set by Hide, which is free to all. */
        const val EXTRA_ICON = "icon"
    }
}
