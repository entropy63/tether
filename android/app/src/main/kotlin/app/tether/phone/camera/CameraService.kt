package app.tether.phone.camera

import android.Manifest
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import app.tether.phone.TetherApp
import java.io.FileDescriptor
import java.io.PrintWriter

/**
 * Runs while the switch "Use as the PC's camera" is on. Android lets an app use the camera in the
 * background only through a service that was started from the screen, and for as long as that runs.
 * It does nothing itself, and Stop on its notice does not end it, or that right would be lost.
 */
class CameraService : Service() {
    private val camera get() = (application as TetherApp).camera

    override fun onBind(intent: Intent?) = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // Android demands this first, even from a service that stops right after.
        try {
            startForeground(
                CameraNotices.SERVICE_ID, CameraNotices(this).notice(camera.state.value),
                ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA,
            )
        } catch (e: RuntimeException) {
            return refused()
        }
        if (!camera.switchedOn) {
            stopSelf()
            return START_NOT_STICKY
        }
        // Before Android 14 the service may start without it, and the camera then would not.
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) return refused()
        camera.serviceStarted()
        return START_STICKY
    }

    private fun refused(): Int {
        camera.serviceStopped()
        stopSelf()
        return START_NOT_STICKY
    }

    override fun onDestroy() = camera.serviceStopped()

    /** For `adb shell dumpsys activity service CameraService`: why a camera did not start. */
    override fun dump(to: FileDescriptor?, writer: PrintWriter, args: Array<out String>?) {
        writer.println(camera.record.text())
    }

    companion object {
        /** `false`: Android refuses it, from the background. Then the person has to tap. */
        fun start(context: Context): Boolean = try {
            context.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED &&
                context.startForegroundService(Intent(context, CameraService::class.java)) != null
        } catch (e: RuntimeException) {
            false
        }
    }
}

/** The buttons on the camera's notice, and its clearing. Not exported: only that notice reaches it. */
class CameraReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val camera = (context.applicationContext as TetherApp).camera
        when (intent.action) {
            STOP -> camera.stop()
            FLIP -> camera.flip()
            CLEARED -> camera.noticeCleared()
        }
    }

    companion object {
        const val STOP = "app.tether.phone.CAMERA_STOP"
        const val FLIP = "app.tether.phone.CAMERA_FLIP"
        const val CLEARED = "app.tether.phone.CAMERA_NOTICE_CLEARED"
    }
}
