package app.tether.phone.clip

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import app.tether.phone.MainActivity
import app.tether.phone.R
import app.tether.phone.quick.SwitchReceiver

/** The quiet notifications. They never carry anything that was copied. */
class Notices(private val context: Context) {
    private val manager = context.getSystemService(NotificationManager::class.java)

    private fun open(action: String? = null): PendingIntent = PendingIntent.getActivity(
        context,
        0,
        // With an action of its own it is a PendingIntent of its own, and the one tap
        // reaches the screen that is already there.
        Intent(context, MainActivity::class.java).setAction(action)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
        PendingIntent.FLAG_IMMUTABLE,
    )

    private fun builder(): Notification.Builder {
        manager.createNotificationChannel(
            NotificationChannel(
                CHANNEL,
                context.getString(R.string.clip_channel),
                NotificationManager.IMPORTANCE_LOW,
            ).apply { setShowBadge(false) },
        )
        return builder(CHANNEL)
    }

    private fun builder(channel: String): Notification.Builder {
        return Notification.Builder(context, channel)
            .setSmallIcon(R.drawable.ic_duplicate)
            .setContentIntent(open())
    }

    /** [audioOn] is what the PC last said of the phone's sound; `null` shows no button for it. */
    fun service(status: SyncStatus, audioOn: Boolean? = null): Notification = running(status, audioOn, hide = false)

    fun update(status: SyncStatus, audioOn: Boolean? = null) = post(SERVICE_ID, service(status, audioOn))

    fun serviceShown() = manager.activeNotifications.any { it.id == SERVICE_ID }

    /** In place of the service's own, once that was cleared. */
    fun returned(status: SyncStatus, audioOn: Boolean?) = post(RETURNED_ID, running(status, audioOn, hide = true))

    fun cancelReturned() = manager.cancel(RETURNED_ID)

    private fun running(status: SyncStatus, audioOn: Boolean?, hide: Boolean): Notification {
        val connected = status == SyncStatus.Synced || status == SyncStatus.OffOnPc
        return builder()
            .setContentTitle(context.getString(R.string.clip_channel))
            .setContentText(context.getString(line(status)))
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setDeleteIntent(tell(SwitchReceiver.CLEARED))
            .apply {
                // Hiding changes nothing but this notice, so it needs no unlocking.
                if (hide) addAction(button(R.drawable.ic_close, R.string.quick_hide, SwitchReceiver.HIDE, unlock = false))
            }
            .addAction(button(R.drawable.ic_sync_off, R.string.quick_sync_off, SwitchReceiver.SYNC_OFF))
            .apply { if (connected) audioButton(audioOn)?.let(::addAction) }
            .build()
    }

    /** Left behind when sync is switched off from the notification; it can be swiped away. */
    fun syncOff(audioOn: Boolean?) = post(
        OFF_ID,
        builder()
            .setContentTitle(context.getString(R.string.quick_sync_is_off))
            .setOnlyAlertOnce(true)
            .addAction(button(R.drawable.ic_duplicate, R.string.quick_sync_on, SwitchReceiver.SYNC_ON))
            .apply { audioButton(audioOn)?.let(::addAction) }
            .build(),
    )

    fun cancelSyncOff() = manager.cancel(OFF_ID)

    private fun audioButton(on: Boolean?) = when (on) {
        true -> button(R.drawable.ic_headphones, R.string.quick_audio_off, SwitchReceiver.AUDIO_OFF)
        false -> button(R.drawable.ic_headphones, R.string.quick_audio_on, SwitchReceiver.AUDIO_ON)
        null -> null
    }

    /** Asks for the phone to be unlocked first, unless [unlock] says it need not be. */
    private fun button(icon: Int, label: Int, what: String, unlock: Boolean = true) = Notification.Action.Builder(
        Icon.createWithResource(context, icon),
        context.getString(label),
        tell(what),
    ).setAuthenticationRequired(unlock).build()

    private fun tell(what: String) = PendingIntent.getBroadcast(
        context,
        0,
        Intent(context, SwitchReceiver::class.java).setAction(what),
        PendingIntent.FLAG_IMMUTABLE,
    )

    /** After a restart Android asks again before it shows the app the logs, and only in front. */
    fun resume() = post(
        RESUME_ID,
        builder(resumeChannel())
            .setContentTitle(context.getString(R.string.clip_resume))
            .setContentText(context.getString(R.string.clip_resume_then))
            .setContentIntent(open(ACTION_RESUME))
            .setAutoCancel(true)
            .setOnlyAlertOnce(true)
            .build(),
    )

    /**
     * A channel apart from the running service's: Android then shows this one above the
     * silent notices and does not fold the two into a group that takes a second tap.
     * Seen, not heard.
     */
    private fun resumeChannel(): String {
        manager.createNotificationChannel(
            NotificationChannel(
                RESUME_CHANNEL,
                context.getString(R.string.clip_resume_channel),
                NotificationManager.IMPORTANCE_DEFAULT,
            ).apply {
                setShowBadge(false)
                setSound(null, null)
                enableVibration(false)
            },
        )
        return RESUME_CHANNEL
    }

    fun cancelResume() = manager.cancel(RESUME_ID)

    /** A file the PC sent is on its way. It is not named: a name can say a lot. */
    fun incoming(id: String, percent: Int, failed: Boolean) {
        val notice = builder(fileChannel()).setOnlyAlertOnce(true)
        if (failed) {
            notice.setContentTitle(context.getString(R.string.file_failed)).setAutoCancel(true)
        } else {
            val cancel = PendingIntent.getBroadcast(
                context,
                id.hashCode(),
                Intent(context, SwitchReceiver::class.java).setAction(SwitchReceiver.CANCEL_FILE)
                    .putExtra(SwitchReceiver.EXTRA_ID, id),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            notice.setContentTitle(context.getString(R.string.file_coming))
                .setOngoing(true)
                .setProgress(100, percent, false)
                .addAction(
                    Notification.Action.Builder(
                        Icon.createWithResource(context, R.drawable.ic_close),
                        context.getString(R.string.file_cancel),
                        cancel,
                    ).build(),
                )
        }
        postFile(id, notice.build())
    }

    fun received(id: String, saved: Boolean) = postFile(
        id,
        builder(fileChannel())
            .setContentTitle(context.getString(if (saved) R.string.file_saved else R.string.file_not_saved))
            .setContentText(context.getString(R.string.file_open))
            .setAutoCancel(true)
            .build(),
    )

    fun cancelIncoming(id: String) = manager.cancel(id, FILE_ID)

    private fun fileChannel(): String {
        manager.createNotificationChannel(
            NotificationChannel(
                FILE_CHANNEL,
                context.getString(R.string.file_channel),
                NotificationManager.IMPORTANCE_DEFAULT,
            ).apply { setShowBadge(false) },
        )
        return FILE_CHANNEL
    }

    @SuppressLint("MissingPermission", "NotificationPermission")
    private fun postFile(id: String, notification: Notification) {
        if (manager.areNotificationsEnabled()) manager.notify(id, FILE_ID, notification)
    }

    // Checked just above the call, which lint does not see through.
    @SuppressLint("MissingPermission", "NotificationPermission")
    private fun post(id: Int, notification: Notification) {
        if (manager.areNotificationsEnabled()) manager.notify(id, notification)
    }

    private fun line(status: SyncStatus) = when (status) {
        SyncStatus.Off -> R.string.clip_status_off
        SyncStatus.NoLocalNetwork -> R.string.clip_status_no_local_network
        SyncStatus.NotPaired -> R.string.clip_status_not_paired
        SyncStatus.Waiting -> R.string.clip_status_waiting
        SyncStatus.Connecting -> R.string.clip_status_connecting
        SyncStatus.Synced -> R.string.clip_status_synced
        SyncStatus.OffOnPc -> R.string.clip_status_off_on_pc
        SyncStatus.Mismatch -> R.string.clip_status_mismatch
        SyncStatus.Locked -> R.string.clip_status_locked
    }

    companion object {
        /** "Tap to resume clipboard sync" was tapped. */
        const val ACTION_RESUME = "app.tether.phone.RESUME_SYNC"

        /** Whether [intent] is that tap, and not the same screen brought back from recents. */
        fun asksToResume(intent: Intent) =
            intent.action == ACTION_RESUME && intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0

        private const val CHANNEL = "clipboard"
        private const val RESUME_CHANNEL = "resume"
        const val SERVICE_ID = 41
        private const val RESUME_ID = 42
        const val OFF_ID = 43
        private const val FILE_CHANNEL = "files"
        private const val FILE_ID = 44
        const val RETURNED_ID = 45
    }
}
