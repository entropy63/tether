package app.tether.phone.ui.clip

import android.Manifest
import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import app.tether.phone.BuildConfig
import app.tether.phone.R
import app.tether.phone.clip.ClipAccess
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.ThisDevice
import app.tether.phone.ui.Tile
import app.tether.phone.ui.TileTitle
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/** What the setup card's buttons do. */
class SetupActions(
    /** Makes Android ask for log access again. */
    val logAgain: () -> Unit = {},
    val overlay: () -> Unit = {},
    val battery: () -> Unit = {},
    val notifications: () -> Unit = {},
    /** Android's Accessibility page. */
    val noticer: () -> Unit = {},
)

private const val GRANT = "adb shell pm grant --user 0 ${BuildConfig.APPLICATION_ID} android.permission.READ_LOGS"

private const val STILL_SENT = "copies are still sent when you open Tether, share to Tether, or use the Quick Settings tile."

/** Opens Android's own pages and questions. */
@Composable
fun rememberSetupActions(logAgain: () -> Unit, changed: () -> Unit): SetupActions {
    val context = LocalContext.current
    val activity = LocalActivity.current
    var blocked by rememberSaveable { mutableStateOf(false) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { yes ->
        @SuppressLint("InlinedApi")
        val again = activity?.shouldShowRequestPermissionRationale(Manifest.permission.POST_NOTIFICATIONS)
        blocked = !yes && again == false
        changed()
    }
    val own = Uri.fromParts("package", context.packageName, null)
    return SetupActions(
        logAgain = logAgain,
        noticer = { context.open(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)) },
        overlay = { context.open(Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, own)) },
        battery = {
            // Sync has to stay running, which is what this exemption is for.
            @SuppressLint("BatteryLife")
            val request = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, own)
            context.open(request)
        },
        notifications = {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && !blocked &&
                context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
            ) {
                ask.launch(Manifest.permission.POST_NOTIFICATIONS)
            } else {
                context.open(
                    Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                        .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName),
                )
            }
        },
    )
}

private fun Context.open(intent: Intent) {
    try {
        startActivity(intent)
    } catch (_: ActivityNotFoundException) {
        // A phone without that page: nothing to open, and nothing to crash over.
    }
}

/**
 * What the phone still has to allow. [folding]: closed until asked for, as on the
 * clipboard screen. In Settings it is always open, and says so when nothing is missing.
 */
@Composable
fun SyncSetup(access: ClipAccess, actions: SetupActions, folding: Boolean, modifier: Modifier = Modifier) {
    val colors = LocalColors.current
    val missing = setupItems(access)
    var open by rememberSaveable { mutableStateOf(false) }
    if (missing.isEmpty()) {
        if (!folding) {
            Tile(modifier.fillMaxWidth()) {
                TileTitle("Sync setup")
                Label("Everything background sync needs is allowed.", inter(14f, 550))
            }
        }
        return
    }
    // These two are never folded away: log access comes back after every restart, and
    // without notifications nothing can say so.
    val askLog = SetupItem.LogAgain in missing
    val askNotices = SetupItem.Notifications in missing
    val urgent = askLog || askNotices
    val rest = missing - SetupItem.LogAgain - SetupItem.Notifications
    val shown = !folding || open
    Tile(modifier.fillMaxWidth()) {
        if (askLog) LogStep(access, actions.logAgain)
        if (askNotices) {
            Step(
                R.drawable.ic_bell, "Allow notifications",
                "To say when sync needs a tap from you, and to show Stop when the PC rings.",
                "Allow", actions.notifications,
            )
        }
        if (rest.isNotEmpty()) {
            Row(
                Modifier
                    .fillMaxWidth()
                    .then(
                        if (folding) Modifier.clickable(role = Role.Button) { open = !open } else Modifier,
                    )
                    .heightIn(min = 40.dp)
                    .padding(top = if (urgent) 8.dp else 0.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Column(Modifier.weight(1f)) {
                    Label("Sync setup", inter(14f, 650))
                    Label(
                        if (rest.size == 1) "1 thing to allow" else "${rest.size} things to allow",
                        inter(12f, 450), Modifier.padding(top = 2.dp), colors.muted,
                    )
                }
                if (folding) Label(if (open) "Hide" else "Set up", inter(13f, 700), color = colors.accent)
            }
            if (shown) {
                rest.forEach { item ->
                    when (item) {
                        SetupItem.Noticer -> Step(
                            R.drawable.ic_clipboard, "No log access box",
                            "Turn on “Tether: notice copies” under Accessibility. It hears Android’s “Copied” " +
                                "message and cannot see other apps’ screens. If Android says “Restricted " +
                                "setting”: App info, ⋮, Allow restricted settings, then try again.",
                            "Open", actions.noticer,
                        )
                        SetupItem.ReadLogs -> Step(
                            R.drawable.ic_clipboard, "Read copies in background",
                            "To send what you copy in other apps. Given once, from the PC, with adb:",
                            command = GRANT,
                        )
                        SetupItem.Overlay -> Step(
                            R.drawable.ic_duplicate, "Appear on top",
                            if (access.noticing) {
                                "To show Stop when the PC rings."
                            } else {
                                "To read a new copy while another app is open, and to show Stop when the PC rings."
                            },
                            "Allow", actions.overlay,
                        )
                        SetupItem.Battery -> Step(
                            R.drawable.ic_battery, "Run in the background",
                            "So sync keeps working when Tether is closed.", "Allow", actions.battery,
                        )
                        SetupItem.LogAgain, SetupItem.Notifications -> {}
                    }
                }
            }
        }
        Label(
            "Without ${if (missing.size == 1) "this" else "these"}, $STILL_SENT",
            inter(12f, 450, 1.4f), Modifier.padding(top = 8.dp), colors.muted,
        )
    }
}

/** Says what the last press of Allow came to, and what to do about it. */
@Composable
private fun LogStep(access: ClipAccess, allow: () -> Unit) {
    val (title, why) = when {
        access.logChecking && access.logQuiet ->
            "Checking log access" to "No box yet. If none comes, restart the ${ThisDevice.word} and press Allow."
        access.logChecking ->
            "Checking log access" to "If Android asks, choose “Allow one-time access”."
        access.logRefused && access.logNoAnswer ->
            "Log access is not working" to "Android has not answered. Restart the ${ThisDevice.word}, then press Allow."
        access.logRefused && access.logTooSoon ->
            "Log access is not working" to
                "Android repeats its last no for a minute. Wait a minute, then press Try again."
        access.logRefused && access.logBoxSeen ->
            "Log access is not working" to
                "Wait a minute, press Try again and choose “Allow one-time access”."
        access.logRefused ->
            "Log access is not working" to
                "Android said no without asking. Wait a minute and try again. " +
                "If it stays like this, open Copy check in Settings."
        else -> "Android needs you to allow log access again" to "It asks again after a restart."
    }
    val button = when {
        access.logChecking -> "Checking"
        access.logRefused -> "Try again"
        else -> "Allow"
    }
    Step(R.drawable.ic_clipboard, title, why, button, allow)
}

@Composable
private fun Step(
    icon: Int,
    title: String,
    why: String,
    button: String? = null,
    onClick: () -> Unit = {},
    command: String? = null,
) {
    val colors = LocalColors.current
    Row(
        Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 2.dp),
        verticalAlignment = if (command == null) Alignment.CenterVertically else Alignment.Top,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(
            Modifier.size(40.dp).clip(RoundedCornerShape(10.dp)).background(colors.raise),
            contentAlignment = Alignment.Center,
        ) { Glyph(icon, 20.dp, colors.icon) }
        Column(Modifier.weight(1f)) {
            Label(title, inter(13.5f, 650))
            Label(why, inter(12f, 450, 1.35f), Modifier.padding(top = 2.dp), colors.muted)
            if (command != null) {
                SelectionContainer {
                    Label(
                        command,
                        inter(11.5f, 550, 1.4f),
                        Modifier
                            .padding(top = 6.dp)
                            .clip(RoundedCornerShape(8.dp))
                            .background(colors.raise)
                            .padding(horizontal = 8.dp, vertical = 6.dp),
                    )
                }
            }
        }
        if (button != null) {
            SmallButton(button, onClick, fill = colors.accent, ink = colors.onAccent)
        }
    }
}
