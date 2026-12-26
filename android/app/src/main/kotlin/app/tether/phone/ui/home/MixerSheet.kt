package app.tether.phone.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import app.tether.phone.R
import app.tether.phone.link.Command
import app.tether.phone.link.LinkUi
import app.tether.phone.link.MixerApp
import app.tether.phone.link.MixerFeed
import app.tether.phone.link.MixerUi
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.Sheet
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlinx.coroutines.flow.MutableStateFlow

/**
 * The mixer menu. It asks the PC only while it is on the screen: leaving the app
 * stops it as closing does.
 */
@Composable
fun MixerMenu(
    pcName: String,
    newFeed: () -> MixerFeed,
    run: (Command) -> Unit,
    mic: MicUi?,
    /** As [run], but the person hears of it when the PC says no. */
    runAloud: (Command) -> Unit,
    notice: String?,
    failures: Int,
    onDismiss: () -> Unit,
) {
    var feed by remember { mutableStateOf<MixerFeed?>(null) }
    LifecycleStartEffect(Unit) {
        feed = newFeed().also { it.start() }
        onStopOrDispose {
            feed?.stop()
            feed = null
        }
    }
    val none = remember { MutableStateFlow(MixerUi()) }
    val ui by (feed?.ui ?: none).collectAsState()
    Sheet(onDismiss) { MixerContent(pcName, ui, run, mic, runAloud, notice, failures) }
}

/** The inside of [MixerMenu]. */
@Composable
fun ColumnScope.MixerContent(
    pcName: String,
    ui: MixerUi,
    run: (Command) -> Unit,
    mic: MicUi? = null,
    runAloud: (Command) -> Unit = run,
    /** What came of the last command, if it is worth a word. */
    notice: String? = null,
    /** [LinkUi.failures]: a list that has not changed does not come again to say so. */
    failures: Int = 0,
) {
    val colors = LocalColors.current
    Label("App volume", inter(20f, 700))
    Label(pcName, inter(13f, 450), Modifier.padding(top = 4.dp, bottom = 8.dp), colors.muted)
    if (mic != null) MicRow(mic, run, runAloud)
    if (notice != null) {
        Label(
            notice, inter(13f, 600),
            Modifier.padding(top = 4.dp).semantics { liveRegion = LiveRegionMode.Polite },
            colors.warn,
        )
    }
    if (mic != null) Box(Modifier.padding(top = 8.dp, bottom = 6.dp).fillMaxWidth().height(1.dp).background(colors.line))
    val apps = ui.apps
    val note = when {
        ui.lost -> "Cannot reach the PC. Trying again."
        apps == null -> "Asking the PC…"
        apps.isEmpty() -> "Nothing on the PC is using sound."
        else -> null
    }
    if (note != null) Label(note, inter(14f, 500), Modifier.padding(vertical = 8.dp).testTag("mixer-note"), colors.muted)
    apps?.forEach { app ->
        key(app.id) { AppRow(app, ui.rev to failures, !ui.lost, run) }
    }
}

@Composable
private fun MicRow(ui: MicUi, run: (Command) -> Unit, runAloud: (Command) -> Unit) {
    val volume = ui.mic.volume
    val muted = ui.live && ui.mic.muted
    SoundRow(
        // Out of reach it does not say what may no longer be so.
        "Microphone", if (!ui.live) "—" else if (muted) "Muted" else "On", volume, muted, R.drawable.ic_mic_off,
        enabled = ui.live, heard = ui.heard, tag = "mute-microphone",
        // Whoever thinks it is muted and is not must know. A level is seen to go back.
        mute = { runAloud(Command.SetMicMuted(it)) },
        set = { run(Command.SetMicVolume(it)) },
    )
}

@Composable
private fun AppRow(app: MixerApp, heard: Any, enabled: Boolean, run: (Command) -> Unit) {
    val now = when {
        app.muted -> "Muted"
        app.playing -> "Playing"
        else -> "Quiet"
    }
    SoundRow(
        app.name, now, app.volume, app.muted, R.drawable.ic_mute,
        enabled, heard, tag = "mute-${app.id}",
        mute = { run(Command.SetAppMuted(app.id, it)) },
        set = { run(Command.SetAppVolume(app.id, it)) },
    )
}

/** One thing with a volume: its name, what it does [now], a button to mute it and a slider. */
@Composable
private fun SoundRow(
    name: String,
    now: String,
    volume: Int,
    muted: Boolean,
    icon: Int,
    enabled: Boolean,
    heard: Any,
    tag: String,
    mute: (Boolean) -> Unit,
    set: (Int) -> Unit,
) {
    val colors = LocalColors.current
    Column(Modifier.fillMaxWidth().padding(top = 14.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Column(Modifier.weight(1f)) {
                Label(name, inter(14.5f, 650), lines = 1)
                Label("$now · $volume%", inter(12f, 450), Modifier.padding(top = 2.dp), colors.muted)
            }
            Button(
                { mute(!muted) },
                kind = if (muted) ButtonKind.Primary else ButtonKind.Secondary,
                enabled = enabled,
                modifier = Modifier.testTag(tag),
            ) { Glyph(icon, 20.dp, description = (if (muted) "Unmute " else "Mute ") + name) }
        }
        VolumeSlider(volume, enabled, "$name volume", heard, set)
    }
}
