package app.tether.phone.clip

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import app.tether.phone.MainActivity
import app.tether.phone.R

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

    fun service(status: SyncStatus): Notification = builder()
        .setContentTitle(context.getString(R.string.clip_channel))
        .setContentText(context.getString(line(status)))
        .setOngoing(true)
        .setOnlyAlertOnce(true)
        .build()

    fun update(status: SyncStatus) = post(SERVICE_ID, service(status))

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
    }
}
