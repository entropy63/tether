package app.tether.phone.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.link.Command
import app.tether.phone.link.SongUi
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.Tile
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherColors
import app.tether.phone.ui.theme.inter

/** The box "Sound": with the song while the PC plays one, see [rememberPcSong]. */
@Composable
internal fun SoundBox(
    wide: Boolean,
    ui: HomeUi,
    song: SongUi?,
    run: (Command) -> Unit,
    mixer: () -> Unit,
    clock: () -> Long,
    modifier: Modifier,
) = when {
    song == null -> if (wide) WideSound(ui, run, mixer, modifier) else SmallSound(ui, run, mixer, modifier)
    wide -> SongWide(song, ui, run, mixer, clock, modifier)
    else -> SongSmall(song, ui, run, mixer, modifier)
}

/** The box "Sound" on half a row. */
@Composable
private fun SmallSound(ui: HomeUi, run: (Command) -> Unit, mixer: () -> Unit, modifier: Modifier) {
    Tile(modifier) {
        LinkedTitle("Sound", "Apps ›", ui.mixerShown, "App volume", "mixer", ui.enabled, mixer)
        if (ui.volumeShown) {
            VolumeSlider(ui.volume, ui.enabled, heard = ui.stateAt) { run(Command.SetVolume(it)) }
        } else {
            Spacer(Modifier.height(10.dp))
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (ui.muteShown) MuteButton(ui, run, Modifier.weight(1f))
            PlayButton(ui, run, Modifier.weight(1f))
            NextButton(ui, run, Modifier.weight(1f))
        }
        ui.mic?.let { MicButton(it, run) }
    }
}

/** The box "Sound" on a whole row: the buttons beside each other, the volume below them. */
@Composable
private fun WideSound(ui: HomeUi, run: (Command) -> Unit, mixer: () -> Unit, modifier: Modifier) {
    Tile(modifier) {
        LinkedTitle(
            "Sound", "Apps ›", ui.mixerShown, "App volume", "mixer", ui.enabled, mixer, Modifier.padding(bottom = 10.dp),
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (ui.muteShown) MuteButton(ui, run, Modifier.weight(1f))
            PlayButton(ui, run, Modifier.weight(1.35f))
            NextButton(ui, run, Modifier.weight(1f))
            ui.mic?.let { MicIcon(it, run, Modifier.weight(1f)) }
        }
        if (ui.volumeShown) {
            Row(
                Modifier.padding(top = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Glyph(R.drawable.ic_speaker, 20.dp, LocalColors.current.muted)
                Box(Modifier.weight(1f)) {
                    VolumeSlider(ui.volume, ui.enabled, heard = ui.stateAt) { run(Command.SetVolume(it)) }
                }
            }
        }
    }
}

@Composable
private fun MuteButton(ui: HomeUi, run: (Command) -> Unit, modifier: Modifier) {
    MediaButton(
        R.drawable.ic_mute, if (ui.muted == true) "Unmute" else "Mute", ui.enabled,
        modifier, selected = ui.muted == true,
    ) { run(Command.SetMuted(ui.muted != true)) }
}

@Composable
private fun PlayButton(ui: HomeUi, run: (Command) -> Unit, modifier: Modifier) {
    MediaButton(R.drawable.ic_pause, "Play or pause", ui.enabled, modifier, primary = ui.enabled) {
        run(Command.PlayPause)
    }
}

@Composable
private fun NextButton(ui: HomeUi, run: (Command) -> Unit, modifier: Modifier) {
    MediaButton(R.drawable.ic_next, "Next track", ui.enabled, modifier) {
        run(Command.NextTrack)
    }
}

@Composable
private fun MicButton(ui: MicUi, run: (Command) -> Unit) {
    val colors = LocalColors.current
    val muted = ui.live && ui.mic.muted
    val ink = if (muted) colors.danger else colors.text
    Row(
        Modifier
            .padding(top = 8.dp)
            .fillMaxWidth()
            .heightIn(min = 40.dp)
            .micGround(ui, colors, run)
            .padding(horizontal = 8.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Glyph(if (muted) R.drawable.ic_mic_off else R.drawable.ic_mic, 20.dp, ink)
        TextUpTo { Label(micText(ui), inter(13f, 650), color = ink) }
    }
}

/** The same without its words, for a screen reader only. */
@Composable
private fun MicIcon(ui: MicUi, run: (Command) -> Unit, modifier: Modifier) {
    val colors = LocalColors.current
    val muted = ui.live && ui.mic.muted
    Box(modifier.height(40.dp).micGround(ui, colors, run), Alignment.Center) {
        Glyph(
            if (muted) R.drawable.ic_mic_off else R.drawable.ic_mic, 20.dp,
            if (muted) colors.danger else colors.text, micText(ui),
        )
    }
}

/** Out of reach it does not say what may no longer be so. */
private fun micText(ui: MicUi) = if (!ui.live) "Mic" else if (ui.mic.muted) "Mic muted" else "Mic on"

private fun Modifier.micGround(ui: MicUi, colors: TetherColors, run: (Command) -> Unit): Modifier {
    val shape = RoundedCornerShape(11.dp)
    val muted = ui.live && ui.mic.muted
    return clip(shape)
        .background(if (muted) colors.dangerFill else colors.raise)
        .then(if (muted) Modifier.border(1.5.dp, colors.danger, shape) else Modifier)
        .clickable(
            enabled = ui.live, role = Role.Button,
            onClickLabel = if (muted) "Unmute the microphone" else "Mute the microphone",
        ) { run(Command.SetMicMuted(!muted)) }
        .testTag("mic")
}

@Composable
private fun MediaButton(
    icon: Int,
    description: String,
    enabled: Boolean,
    modifier: Modifier,
    primary: Boolean = false,
    selected: Boolean = false,
    onClick: () -> Unit,
) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(11.dp)
    val fill = when {
        primary -> colors.accent
        selected -> colors.selected
        else -> colors.raise
    }
    val ink = when {
        primary -> colors.onAccent
        selected -> colors.onSelected
        else -> colors.text
    }
    Box(
        modifier
            .height(40.dp)
            .clip(shape)
            .background(fill)
            .then(if (selected) Modifier.border(1.5.dp, colors.accent, shape) else Modifier)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { Glyph(icon, 20.dp, ink, description) }
}
