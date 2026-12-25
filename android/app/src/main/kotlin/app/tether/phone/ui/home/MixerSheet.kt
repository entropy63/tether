package app.tether.phone.ui.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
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
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import app.tether.phone.R
import app.tether.phone.link.Command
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
    Sheet(onDismiss) { MixerContent(pcName, ui, run) }
}

/** The inside of [MixerMenu]. */
@Composable
fun ColumnScope.MixerContent(pcName: String, ui: MixerUi, run: (Command) -> Unit) {
    val colors = LocalColors.current
    Label("App volume", inter(20f, 700))
    Label(pcName, inter(13f, 450), Modifier.padding(top = 4.dp, bottom = 8.dp), colors.muted)
    val apps = ui.apps
    val note = when {
        ui.lost -> "Cannot reach the PC. Trying again."
        apps == null -> "Asking the PC…"
        apps.isEmpty() -> "Nothing on the PC is using sound."
        else -> null
    }
    if (note != null) Label(note, inter(14f, 500), Modifier.padding(vertical = 8.dp).testTag("mixer-note"), colors.muted)
    apps?.forEach { app ->
        key(app.id) { AppRow(app, ui.rev, !ui.lost, run) }
    }
}

@Composable
private fun AppRow(app: MixerApp, rev: Long, enabled: Boolean, run: (Command) -> Unit) {
    val colors = LocalColors.current
    Column(Modifier.fillMaxWidth().padding(top = 14.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Column(Modifier.weight(1f)) {
                Label(app.name, inter(14.5f, 650), lines = 1)
                val now = when {
                    app.muted -> "Muted"
                    app.playing -> "Playing"
                    else -> "Quiet"
                }
                Label("$now · ${app.volume}%", inter(12f, 450), Modifier.padding(top = 2.dp), colors.muted)
            }
            Button(
                { run(Command.SetAppMuted(app.id, !app.muted)) },
                kind = if (app.muted) ButtonKind.Primary else ButtonKind.Secondary,
                enabled = enabled,
                modifier = Modifier.testTag("mute-${app.id}"),
            ) {
                Glyph(
                    R.drawable.ic_mute, 20.dp,
                    description = (if (app.muted) "Unmute " else "Mute ") + app.name,
                )
            }
        }
        VolumeSlider(app.volume, enabled, "${app.name} volume", heard = rev) {
            run(Command.SetAppVolume(app.id, it))
        }
    }
}
