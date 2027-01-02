package app.tether.phone.clip

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import android.view.View
import android.widget.RemoteViews
import app.tether.phone.MainActivity
import app.tether.phone.R
import app.tether.phone.TetherApp
import app.tether.phone.ofPc
import app.tether.phone.quick.SwitchReceiver
import app.tether.phone.ui.ThisDevice

/** The quiet notifications. They never carry anything that was copied. */
class Notices(private val context: Context) {
    private val manager = context.getSystemService(NotificationManager::class.java)

    /** The PC in use: what a notice says of a PC is of this one, and so are its buttons, for good. */
    fun pc(): String? = (context.applicationContext as TetherApp).pcs.current.value?.id

    private fun open(action: String? = null, pc: String? = null): PendingIntent = PendingIntent.getActivity(
        context,
        0,
        // With an action of its own it is a PendingIntent of its own, and the one tap
        // reaches the screen that is already there.
        Intent(context, MainActivity::class.java).setAction(action).ofPc(pc)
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

    /**
     * That sync runs. [audioOn] is what the PC last said of the phone's sound; `null` shows no
     * button for it. [locked]: the phone is. [swipe]: Hide was pressed, and Android left it there.
     */
    fun service(
        status: SyncStatus, audioOn: Boolean? = null, locked: Boolean = false, swipe: Boolean = false,
    ): Notification {
        val title = context.getString(R.string.clip_channel)
        val line = context.getString(
            when {
                !swipe -> line(status)
                // Android lets nobody swipe it away while the phone is locked.
                locked -> R.string.quick_unlock_to_hide
                else -> R.string.quick_swipe_to_hide
            },
            ThisDevice.word,
        )
        val sound = audioOn?.takeIf { connected(status) }
        return builder()
            .setContentTitle(title)
            .setContentText(line)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setDeleteIntent(tell(SwitchReceiver.CLEARED))
            // Android shows the labelled buttons only once the notice is unfolded.
            .setStyle(Notification.DecoratedCustomViewStyle())
            .setCustomContentView(folded(title, line, sound, locked))
            .setCustomBigContentView(unfolded(title, line))
            // Hiding changes nothing but this notice, so it needs no unlocking.
            .addAction(button(R.drawable.ic_close, R.string.quick_hide, SwitchReceiver.HIDE, unlock = false))
            .addAction(button(R.drawable.ic_sync_off, R.string.quick_sync_off, SwitchReceiver.SYNC_OFF))
            .apply { audioButton(sound)?.let(::addAction) }
            .build()
    }

    private fun words(title: String, line: String) = RemoteViews(context.packageName, R.layout.notice).apply {
        setTextViewText(R.id.notice_title, title)
        setTextViewText(R.id.notice_line, line)
    }

    private fun folded(title: String, line: String, sound: Boolean?, locked: Boolean) = words(title, line).apply {
        // Android asks for no unlocking when one of these is pressed.
        show(R.id.notice_sound, sound != null && !locked)
        show(R.id.notice_sync, !locked)
        if (sound != null) {
            val (icon, name) = if (sound) R.drawable.ic_mute to R.string.quick_audio_off
            else R.drawable.ic_headphones to R.string.quick_audio_on
            setImageViewResource(R.id.notice_sound, icon)
            setContentDescription(R.id.notice_sound, context.getString(name))
        }
        val turn = if (sound == true) SwitchReceiver.AUDIO_OFF else SwitchReceiver.AUDIO_ON
        setOnClickPendingIntent(R.id.notice_sound, tell(turn, icon = true, pc()))
        setOnClickPendingIntent(R.id.notice_sync, tell(SwitchReceiver.SYNC_OFF, icon = true))
        setOnClickPendingIntent(R.id.notice_hide, tell(SwitchReceiver.HIDE))
    }

    /** Only the words: its buttons are Android's own, below them. */
    private fun unfolded(title: String, line: String) = words(title, line).apply {
        for (icon in listOf(R.id.notice_sound, R.id.notice_sync, R.id.notice_hide)) show(icon, false)
    }

    private fun RemoteViews.show(id: Int, shown: Boolean) =
        setViewVisibility(id, if (shown) View.VISIBLE else View.GONE)

    fun update(status: SyncStatus, audioOn: Boolean? = null, locked: Boolean = false, swipe: Boolean = false) =
        post(SERVICE_ID, service(status, audioOn, locked, swipe))

    fun serviceShown() = shown(SERVICE_ID)

    fun returnedShown() = shown(RETURNED_ID)

    private fun shown(id: Int) = manager.activeNotifications.any { it.id == id }

    /** Android is said not to do this while the service runs. */
    fun cancelService() = manager.cancel(SERVICE_ID)

    /** In place of the service's own, once that was cleared. */
    fun returned(status: SyncStatus, audioOn: Boolean?, locked: Boolean = false) =
        post(RETURNED_ID, service(status, audioOn, locked))

    fun cancelReturned() = manager.cancel(RETURNED_ID)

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
        true -> button(R.drawable.ic_headphones, R.string.quick_audio_off, SwitchReceiver.AUDIO_OFF, pc = pc())
        false -> button(R.drawable.ic_headphones, R.string.quick_audio_on, SwitchReceiver.AUDIO_ON, pc = pc())
        null -> null
    }

    /** Asks for the phone to be unlocked first, unless [unlock] says it need not be. */
    private fun button(
        icon: Int, label: Int, what: String, unlock: Boolean = true, pc: String? = null,
    ) = Notification.Action.Builder(
        Icon.createWithResource(context, icon),
        context.getString(label),
        tell(what, pc = pc),
    ).setAuthenticationRequired(unlock).build()

    /** One from an [icon] is another one to Android, also by its number: what is put in it does not count. */
    private fun tell(what: String, icon: Boolean = false, pc: String? = null) = PendingIntent.getBroadcast(
        context,
        if (icon) 1 else 0,
        Intent(context, SwitchReceiver::class.java).setAction(what).putExtra(SwitchReceiver.EXTRA_ICON, icon)
            .ofPc(pc),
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

    /** It is in [folder], or with `null` could not be saved. [refused]: the chosen folder, which did not take it. */
    fun received(id: String, folder: String?, refused: String? = null) = postFile(
        id,
        builder(fileChannel())
            .setContentTitle(
                if (folder == null) context.getString(R.string.file_not_saved)
                else context.getString(R.string.file_saved, folder),
            )
            .setContentText(
                if (refused == null) context.getString(R.string.file_open)
                else context.getString(R.string.file_refused, refused),
            )
            // The name of a folder may be long.
            .setStyle(
                refused?.let { Notification.BigTextStyle().bigText(context.getString(R.string.file_refused, it)) },
            )
            .setAutoCancel(true)
            .build(),
    )

    /** Downloads on the PC [of] that id have finished. None is named; a later notice takes the place of this one. */
    fun downloads(count: Int, pcName: String, of: String? = null) {
        manager.createNotificationChannel(
            NotificationChannel(
                DOWNLOADS_CHANNEL, context.getString(R.string.downloads_channel), NotificationManager.IMPORTANCE_DEFAULT,
            ).apply { setShowBadge(false) },
        )
        val pc = pcName.ifBlank { context.getString(R.string.downloads_pc) }
        post(
            DOWNLOADS_ID,
            builder(DOWNLOADS_CHANNEL)
                .setSmallIcon(R.drawable.ic_download)
                .setContentTitle(
                    if (count == 1) context.getString(R.string.downloads_one, pc)
                    else context.getString(R.string.downloads_many, count, pc),
                )
                .setContentIntent(open(ACTION_DOWNLOADS, of))
                .setAutoCancel(true)
                .build(),
        )
    }

    fun cancelDownloads() = manager.cancel(DOWNLOADS_ID)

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
        /** Whether the PC can be asked for anything just now. */
        fun connected(status: SyncStatus) = status == SyncStatus.Synced || status == SyncStatus.OffOnPc

        /** "Tap to resume clipboard sync" was tapped. */
        const val ACTION_RESUME = "app.tether.phone.RESUME_SYNC"

        /** Whether [intent] is that tap, and not the same screen brought back from recents. */
        fun asksToResume(intent: Intent) =
            intent.action == ACTION_RESUME && intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0

        /** The notice about finished downloads was tapped. */
        const val ACTION_DOWNLOADS = "app.tether.phone.DOWNLOADS"

        fun asksForDownloads(intent: Intent) =
            intent.action == ACTION_DOWNLOADS && intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0

        private const val CHANNEL = "clipboard"
        private const val DOWNLOADS_CHANNEL = "downloads"
        const val DOWNLOADS_ID = 46
        private const val RESUME_CHANNEL = "resume"
        const val SERVICE_ID = 41
        const val RESUME_ID = 42
        const val OFF_ID = 43
        private const val FILE_CHANNEL = "files"
        const val FILE_ID = 44
        const val RETURNED_ID = 45
    }
}
