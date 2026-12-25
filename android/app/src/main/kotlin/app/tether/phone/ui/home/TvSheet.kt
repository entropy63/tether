package app.tether.phone.ui.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import app.tether.phone.link.AudioOutput
import app.tether.phone.link.TvLights
import app.tether.phone.link.TvScreen
import app.tether.phone.link.TvSettings
import app.tether.phone.link.TvSound
import app.tether.phone.ui.Choice
import app.tether.phone.ui.Label
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/** What the "TV mode" tile needs to offer its options. */
data class TvOptions(
    val settings: TvSettings,
    val outputs: List<AudioOutput>,
    /** The PC has lights Tether can switch. */
    val lights: Boolean,
    /** TV mode is on and the chosen sound output did not appear. */
    val soundMissing: Boolean,
)

/** What TV mode does when switched on. Each part can be left alone; a tap is saved at once. */
@Composable
fun TvContent(tv: TvOptions, change: (TvSettings) -> Unit) {
    val colors = LocalColors.current
    val now = tv.settings
    Label("TV mode", inter(20f, 750))
    Label(
        "Used the next time TV mode is switched on.",
        inter(13f, 450), Modifier.padding(top = 4.dp), colors.muted,
    )
    if (tv.soundMissing) {
        Label(
            "The chosen sound output did not appear.",
            inter(13f, 600), Modifier.padding(top = 8.dp), colors.warn,
        )
    }
    Group("Screen") {
        TvScreen.entries.forEach { screen ->
            Option(screen.label, now.screen == screen) { change(now.copy(screen = screen)) }
        }
    }
    if (tv.lights) {
        Group("Lights") {
            TvLights.entries.forEach { lights ->
                Option(lights.label, now.lights == lights) { change(now.copy(lights = lights)) }
            }
        }
    }
    Group("Sound") {
        Option("Let Windows decide", now.sound == null) { change(now.copy(sound = null)) }
        tv.outputs.forEach { output ->
            Option(output.name, now.sound?.id == output.id) {
                change(now.copy(sound = TvSound(output.id, output.name)))
            }
        }
        // A TV that is off is not in the list; the choice stays.
        now.sound?.takeIf { chosen -> tv.outputs.none { it.id == chosen.id } }?.let {
            Option("${it.name} (not connected)", true) {}
        }
    }
}

@Composable
private fun Group(title: String, options: @Composable () -> Unit) {
    Label(title, inter(12.5f, 650), Modifier.padding(top = 18.dp, bottom = 8.dp), LocalColors.current.muted)
    Column(Modifier.selectableGroup(), verticalArrangement = Arrangement.spacedBy(6.dp)) { options() }
}

@Composable
private fun Option(text: String, selected: Boolean, pick: () -> Unit) {
    Choice(selected = selected, onClick = pick, modifier = Modifier.fillMaxWidth()) {
        Label(text, inter(13.5f, 600), Modifier.padding(horizontal = 8.dp))
    }
}
