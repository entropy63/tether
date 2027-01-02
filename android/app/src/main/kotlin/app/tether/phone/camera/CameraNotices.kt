package app.tether.phone.camera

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

/** What the notices say of the camera. They name no PC and no app, and are seen on the lock screen too. */
class CameraNotices(private val context: Context) {
    private val manager = context.getSystemService(NotificationManager::class.java)
    private val device get() = context.getString(R.string.this_device)

    /** [service]: the service runs, and its own notice is there to be changed. */
    fun show(state: CameraState, service: Boolean) {
        if (service) post(SERVICE_ID, notice(state)) else manager.cancel(SERVICE_ID)
        if (state.notice == Notice.Tap || state.notice == Notice.Again) post(TAP_ID, asking(state)) else manager.cancel(TAP_ID)
    }

    /** The service's own. */
    fun notice(state: CameraState): Notification {
        val title = when (state.notice) {
            Notice.On, Notice.Reconnecting -> if (state.sound) R.string.camera_on_sound else R.string.camera_on
            Notice.Stopped -> R.string.camera_stopped
            Notice.Busy -> R.string.camera_busy
            Notice.Hot -> R.string.camera_too_hot
            Notice.None, Notice.Ready, Notice.Tap, Notice.Again -> R.string.camera_ready
        }
        val text = when (state.notice) {
            Notice.On -> when (state.heat) {
                Heat.Fine -> null
                Heat.Warm -> state.video?.let { context.getString(R.string.camera_warm, it.size.height) }
                else -> context.getString(R.string.camera_hot)
            }
            Notice.Reconnecting -> context.getString(R.string.camera_reconnecting)
            Notice.Stopped -> context.getString(R.string.camera_stopped_text)
            Notice.Busy -> context.getString(R.string.camera_busy_text)
            Notice.Hot -> context.getString(R.string.camera_too_hot_text, device)
            Notice.None, Notice.Ready, Notice.Tap, Notice.Again -> context.getString(R.string.camera_ready_text, device)
        }
        val open = PendingIntent.getActivity(
            context, 0,
            Intent(context, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE,
        )
        return builder(CHANNEL, R.string.camera_channel, NotificationManager.IMPORTANCE_LOW)
            .setContentTitle(context.getString(title))
            .setContentText(text)
            .setContentIntent(open)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
            // From Android 14 on it can be swiped away all the same: then it comes back while the camera is on.
            .setDeleteIntent(tell(CameraReceiver.CLEARED))
            .apply {
                if (state.on || state.notice == Notice.Busy || state.notice == Notice.Hot) {
                    addAction(button(R.drawable.ic_close, R.string.camera_stop, CameraReceiver.STOP))
                }
                if (state.notice == Notice.On) addAction(button(R.drawable.ic_restart, R.string.camera_flip, CameraReceiver.FLIP))
            }
            .build()
    }

    /** They only turn it off or round, so they also work on a locked phone. */
    private fun button(icon: Int, label: Int, what: String) = Notification.Action.Builder(
        Icon.createWithResource(context, icon), context.getString(label), tell(what),
    ).build()

    private fun tell(what: String) = PendingIntent.getBroadcast(
        context, 0, Intent(context, CameraReceiver::class.java).setAction(what), PendingIntent.FLAG_IMMUTABLE,
    )

    private fun screen(what: Class<*>) = PendingIntent.getActivity(
        context, 0, Intent(context, what).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE,
    )

    /** Android gives the camera only to an app that the person has just touched. */
    fun asking(state: CameraState): Notification {
        val (title, text) = if (state.notice == Notice.Tap) R.string.camera_wanted to R.string.camera_wanted_text
        else R.string.camera_again to R.string.camera_again_text
        return builder(TAP_CHANNEL, R.string.camera_tap_channel, NotificationManager.IMPORTANCE_HIGH)
            .setContentTitle(context.getString(title))
            .setContentText(context.getString(text))
            .setContentIntent(screen(CameraTapActivity::class.java))
            .setOnlyAlertOnce(true)
            .build()
    }

    /** Lights up the screen where Tether may not open one by itself. */
    fun sign() = post(
        SIGN_ID,
        builder(SIGN_CHANNEL, R.string.camera_sign_channel, NotificationManager.IMPORTANCE_HIGH, silent = true)
            .setContentTitle(context.getString(R.string.camera_on))
            .setFullScreenIntent(screen(CameraSignActivity::class.java), true)
            .setTimeoutAfter(SIGN_MS)
            .build(),
    )

    fun cancelSign() = manager.cancel(SIGN_ID)

    private fun builder(channel: String, name: Int, importance: Int, silent: Boolean = false): Notification.Builder {
        manager.createNotificationChannel(
            NotificationChannel(channel, context.getString(name), importance).apply {
                setShowBadge(false)
                lockscreenVisibility = Notification.VISIBILITY_PUBLIC
                if (silent) {
                    setSound(null, null)
                    enableVibration(false)
                }
            },
        )
        return Notification.Builder(context, channel)
            .setSmallIcon(R.drawable.ic_camera)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
    }

    // Checked just above the call, which lint does not see through.
    @SuppressLint("MissingPermission", "NotificationPermission")
    private fun post(id: Int, notification: Notification) {
        if (manager.areNotificationsEnabled()) manager.notify(id, notification)
    }

    companion object {
        const val SERVICE_ID = 47
        const val TAP_ID = 49
        const val SIGN_ID = 50
        private const val SIGN_MS = 5_000L
        private const val CHANNEL = "camera"
        private const val TAP_CHANNEL = "camera-tap"
        private const val SIGN_CHANNEL = "camera-sign"
    }
}
