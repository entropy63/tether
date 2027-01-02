package app.tether.phone.ui.settings

import android.Manifest
import android.annotation.SuppressLint
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.tether.phone.R
import app.tether.phone.camera.CameraHooks
import app.tether.phone.data.CameraLocked
import app.tether.phone.data.Prefs
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcState
import app.tether.phone.ui.Button
import app.tether.phone.ui.Label
import app.tether.phone.ui.StopWords
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.Tile
import app.tether.phone.ui.TileTitle
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlinx.coroutines.delay

data class CameraUi(
    val on: Boolean = false,
    /** Tether is stopped in the background; the switches show what comes back. */
    val stopped: Boolean = false,
    val front: Boolean = true,
    val locked: CameraLocked = CameraLocked.TurnOn,
    val light: Boolean = false,
    /** `null`: this device cannot. */
    val vibrate: Boolean? = false,
    /** The first thing that is missing for it to work. */
    val missing: CameraMissing? = null,
    /** Without this a dark screen stays dark. */
    val lightMissing: Boolean = false,
    /** Recordings on the PC have the sound of this device. */
    val sound: Boolean = false,
    /** Android was asked for the microphone and does not allow it. */
    val soundRefused: Boolean = false,
    /** The name of the device that the PC asks in place of this one. */
    val other: String? = null,
)

/** In the order in which they are said. */
enum class CameraMissing { Permission, OldPc, OffOnPc, Notices, Battery }

class CameraActions(
    val on: (Boolean) -> Unit = {},
    val front: (Boolean) -> Unit = {},
    val locked: (CameraLocked) -> Unit = {},
    val light: (Boolean) -> Unit = {},
    val vibrate: (Boolean) -> Unit = {},
    val sound: (Boolean) -> Unit = {},
    /** Android's page for Tether, where the microphone can be allowed. */
    val openSettings: () -> Unit = {},
    /** "Use this phone" in place of the other one. */
    val choose: () -> Unit = {},
)

class CameraSettings(val ui: CameraUi, val actions: CameraActions)

/** [pc] is what the PC last said of itself, `null` if it never has. */
internal fun cameraMissing(on: Boolean, allowed: Boolean, denied: Boolean, pc: PcState?, notices: Boolean, unlimited: Boolean) = when {
    !on -> CameraMissing.Permission.takeIf { denied && !allowed }
    !allowed -> CameraMissing.Permission
    pc != null && pc.camera == null -> CameraMissing.OldPc
    pc?.camera == false -> CameraMissing.OffOnPc
    !notices -> CameraMissing.Notices
    // Asleep for long, the phone would not hear the PC.
    !unlimited -> CameraMissing.Battery
    else -> null
}

/** The group, with what Android has to allow for it. */
@SuppressLint("InlinedApi") // The name is only a string; before Android 13 it is never asked for.
@Composable
fun rememberCameraSettings(camera: CameraHooks, prefs: Prefs, link: LinkUi): CameraSettings {
    val context = LocalContext.current
    val activity = LocalActivity.current
    val notices = remember { context.getSystemService(NotificationManager::class.java) }
    fun lights() = Settings.canDrawOverlays(context) ||
        Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE || notices.canUseFullScreenIntent()

    var allowed by remember { mutableStateOf(camera.allowed()) }
    var noticed by remember { mutableStateOf(notices.areNotificationsEnabled()) }
    fun battery() = context.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(context.packageName)
    var unlimited by remember { mutableStateOf(battery()) }
    var mayLight by remember { mutableStateOf(lights()) }
    var denied by rememberSaveable { mutableStateOf(false) }
    var hears by remember { mutableStateOf(camera.hearingAllowed()) }
    var soundDenied by rememberSaveable { mutableStateOf(false) }
    val pc = link.state ?: link.lastState
    val front by camera.front.collectAsStateWithLifecycle()
    // Pressed just now: the PC's next state says whether it is so.
    var choosing by remember { mutableStateOf(false) }
    LaunchedEffect(choosing) {
        delay(10_000)
        choosing = false
    }
    // They may have been changed in Android's settings.
    LifecycleResumeEffect(Unit) {
        allowed = camera.allowed()
        noticed = notices.areNotificationsEnabled()
        mayLight = lights()
        unlimited = battery()
        hears = camera.hearingAllowed()
        onPauseOrDispose {}
    }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        allowed = camera.allowed()
        noticed = notices.areNotificationsEnabled()
        denied = !allowed
        if (allowed) camera.setOn(true)
    }
    val askSound = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { yes ->
        hears = yes
        soundDenied = !yes
        if (yes) camera.setSound(true)
    }
    return CameraSettings(
        CameraUi(
            on = prefs.cameraSwitch,
            stopped = prefs.stopped,
            front = front ?: pc?.cameraFront ?: true,
            locked = prefs.cameraLocked,
            light = prefs.cameraLight,
            vibrate = prefs.cameraVibrate.takeIf { camera.canVibrate },
            missing = cameraMissing(prefs.cameraSwitch, allowed, denied, pc, noticed, unlimited),
            lightMissing = prefs.cameraLight && !mayLight,
            sound = prefs.cameraSound,
            soundRefused = !hears && (prefs.cameraSound || soundDenied),
            other = pc?.cameraChosen?.takeIf { !it.here && !choosing && !prefs.stopped }?.name?.ifBlank { null },
        ),
        CameraActions(
            on = { on ->
                when {
                    !on -> camera.setOn(false)
                    // Android asks no more: only its own page can change that.
                    !allowed && denied && activity?.shouldShowRequestPermissionRationale(Manifest.permission.CAMERA) != true ->
                        openAppInfo(context)
                    allowed && noticed -> camera.setOn(true)
                    else -> ask.launch(
                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                            arrayOf(Manifest.permission.CAMERA, Manifest.permission.POST_NOTIFICATIONS)
                        } else {
                            arrayOf(Manifest.permission.CAMERA)
                        },
                    )
                }
            },
            front = camera::setFront,
            locked = camera::setLocked,
            light = camera::setLight,
            vibrate = camera::setVibrate,
            sound = { on ->
                when {
                    !on || hears -> camera.setSound(on)
                    soundDenied && activity?.shouldShowRequestPermissionRationale(Manifest.permission.RECORD_AUDIO) != true ->
                        openAppInfo(context)
                    else -> askSound.launch(Manifest.permission.RECORD_AUDIO)
                }
            },
            openSettings = { openAppInfo(context) },
            choose = {
                choosing = true
                camera.choose()
            },
        ),
    )
}

private fun openAppInfo(context: Context) {
    runCatching {
        context.startActivity(
            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)),
        )
    }
}

@Composable
internal fun CameraTile(ui: CameraUi, actions: CameraActions) {
    val device = stringResource(R.string.this_device)
    Tile(Modifier.fillMaxWidth(), padding = PaddingValues(0.dp)) {
        Box(Modifier.padding(start = 16.dp, top = 14.dp)) { TileTitle("PC camera") }
        SwitchRow(
            "Use as the PC's camera",
            if (ui.stopped) StopWords.WAITS else "Apps on your PC can turn on this $device's camera. At home only.",
            ui.on, actions.on,
            help = when (ui.missing) {
                CameraMissing.Permission -> "Not allowed yet. Allow the camera for Tether in Android's settings."
                CameraMissing.OldPc -> "Update Tether on your PC."
                CameraMissing.OffOnPc -> "Turn it on in Tether on the PC too, in Phones."
                CameraMissing.Notices -> "Allow notifications too: with them Tether asks you for a tap when Android wants one."
                CameraMissing.Battery -> "Allow “Run in the background” under Sync setup, or a sleeping $device does not hear your PC."
                null -> null
            },
        )
        if (!ui.on) return@Tile
        Divider()
        ui.other?.let { name ->
            ChoiceRow("$name is the camera now", "Your PC asks only that one.") {
                Button(actions.choose, Modifier.heightIn(min = 48.dp), radius = 12.dp) {
                    Label("Use this $device", inter(13f, 700))
                }
            }
            Divider()
        }
        ChoiceRow("Camera", "The one that is used first") {
            Segments("Camera", listOf("Front" to true, "Back" to false), ui.front, actions.front)
        }
        Divider()
        ChoiceRow(
            "When locked",
            if (ui.locked == CameraLocked.TurnOn) "Turn on: no tap needed." else "Ask first: off until you tap the notice.",
        ) {
            Segments(
                "When locked", listOf("Turn on" to CameraLocked.TurnOn, "Ask first" to CameraLocked.Ask),
                ui.locked, actions.locked,
            )
        }
        Divider()
        SwitchRow("Microphone for recordings", "Videos that you record on your PC get sound from this $device.", ui.sound, actions.sound)
        if (ui.soundRefused) {
            ChoiceRow("The microphone is not allowed", "Allow it in Android's settings.") {
                Button(actions.openSettings, Modifier.heightIn(min = 48.dp), radius = 12.dp) { Label("Open settings", inter(13f, 700)) }
            }
        }
        Divider()
        SwitchRow(
            "Light up the screen", "Once, when the camera goes on.", ui.light, actions.light,
            help = if (ui.lightMissing) "Allow “Appear on top” under Sync setup, or the screen stays dark." else null,
        )
        ui.vibrate?.let {
            Divider()
            SwitchRow("Vibrate", "Once, when the camera goes on.", it, actions.vibrate)
        }
    }
}

/** Words, and beside them what there is to press; below them where large text needs the room. */
@Composable
private fun ChoiceRow(title: String, why: String, choice: @Composable () -> Unit) {
    val modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 13.dp)
    if (LocalDensity.current.fontScale > 1.3f) {
        Column(modifier, Arrangement.spacedBy(10.dp)) {
            Words(title, why, Modifier)
            TextUpTo(content = choice)
        }
    } else {
        Row(modifier, Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
            Words(title, why, Modifier.weight(1f))
            choice()
        }
    }
}

@Composable
private fun <T> Segments(name: String, all: List<Pair<String, T>>, chosen: T, choose: (T) -> Unit) = Row(
    Modifier
        .clip(RoundedCornerShape(12.dp))
        .background(LocalColors.current.raise)
        .padding(horizontal = 3.dp)
        .selectableGroup()
        .semantics { contentDescription = name },
) {
    all.forEach { (word, value) -> Size(word, value == chosen) { choose(value) } }
}
