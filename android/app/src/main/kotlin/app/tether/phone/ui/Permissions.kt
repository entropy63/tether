package app.tether.phone.ui

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.LifecycleResumeEffect
import app.tether.phone.ui.setup.Permission

/** Android 17 put the local network behind its own permission; before that there is nothing to ask. */
private const val LOCAL_NETWORK_SINCE = 37

fun hasLocalNetwork(context: Context): Boolean =
    Build.VERSION.SDK_INT < LOCAL_NETWORK_SINCE || granted(context, Manifest.permission.ACCESS_LOCAL_NETWORK)

private fun granted(context: Context, permission: String) =
    context.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED

class PermissionControl(val state: Permission, val allow: () -> Unit)

@Composable
fun rememberCamera(): PermissionControl =
    rememberPermission(Manifest.permission.CAMERA) { granted(it, Manifest.permission.CAMERA) }

// The name is only a string; below API 33 notifications are on unless turned off by hand.
@SuppressLint("InlinedApi")
@Composable
fun rememberNotifications(): PermissionControl =
    rememberPermission(Manifest.permission.POST_NOTIFICATIONS) {
        it.getSystemService(NotificationManager::class.java).areNotificationsEnabled()
    }

// The name is only a string; below API 37 it is never asked for.
@SuppressLint("InlinedApi")
@Composable
fun rememberLocalNetwork(onChange: () -> Unit): PermissionControl =
    rememberPermission(Manifest.permission.ACCESS_LOCAL_NETWORK, onChange) { hasLocalNetwork(it) }

@Composable
private fun rememberPermission(
    name: String,
    onChange: () -> Unit = {},
    check: (Context) -> Boolean,
): PermissionControl {
    val context = LocalContext.current
    val activity: Activity? = LocalActivity.current
    var allowed by remember { mutableStateOf(check(context)) }
    var blocked by rememberSaveable { mutableStateOf(false) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { yes ->
        allowed = yes
        blocked = !yes && activity?.shouldShowRequestPermissionRationale(name) == false
        onChange()
    }
    // It may have been changed on the settings page.
    LifecycleResumeEffect(Unit) {
        val now = check(context)
        if (now != allowed) {
            allowed = now
            onChange()
        }
        onPauseOrDispose {}
    }
    val state = when {
        allowed -> Permission.Allowed
        blocked -> Permission.Blocked
        else -> Permission.Ask
    }
    return PermissionControl(state) {
        if (blocked) {
            context.startActivity(
                Intent(
                    Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                    Uri.fromParts("package", context.packageName, null),
                ),
            )
        } else {
            ask.launch(name)
        }
    }
}
