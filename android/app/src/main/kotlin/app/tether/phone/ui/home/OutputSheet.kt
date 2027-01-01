package app.tether.phone.ui.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.link.AudioOutput
import app.tether.phone.ui.Choice
import app.tether.phone.ui.GiveWay
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

private val headphones = listOf("headphone", "headset", "buds", "airpods")
private val tv = Regex("""\bTV\b""", RegexOption.IGNORE_CASE)

internal fun outputIcon(name: String): Int = when {
    headphones.any { name.contains(it, ignoreCase = true) } -> R.drawable.ic_headphones
    tv.containsMatchIn(name) -> R.drawable.ic_tv
    else -> R.drawable.ic_speaker
}

/** The inside of "Sound output": every output of the PC, by its whole name. */
@Composable
fun OutputContent(pcName: String, outputs: List<AudioOutput>, choose: (AudioOutput) -> Unit) {
    Label("Sound output", inter(20f, 700))
    Label(pcName, inter(13f, 450), Modifier.padding(top = 4.dp, bottom = 16.dp), LocalColors.current.muted)
    Column(
        Modifier.selectableGroup().testTag("every output"),
        verticalArrangement = Arrangement.spacedBy(7.dp),
    ) {
        outputs.forEach { output ->
            // A finger that is down stays with its output when the list changes.
            key(output.id) { OutputChoice(output, enabled = true, whole = true) { choose(output) } }
        }
    }
}

/** One output to choose. [whole]: with all of its name, and a tick on the one in use. */
@Composable
internal fun OutputChoice(output: AudioOutput, enabled: Boolean, whole: Boolean, choose: () -> Unit) {
    Choice(
        selected = output.current,
        onClick = choose,
        enabled = enabled,
        modifier = Modifier.fillMaxWidth(),
        padding = PaddingValues(horizontal = 10.dp, vertical = 8.dp),
    ) {
        val icon = @Composable { Glyph(outputIcon(output.name), 18.dp) }
        if (!whole && LocalDensity.current.fontScale > 1f) {
            GiveWay(9.dp, Modifier.fillMaxWidth(), start = icon) {
                TextUpTo(1.15f) { Label(output.name, inter(13f, 600), lines = 1) }
            }
            return@Choice
        }
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(9.dp),
        ) {
            icon()
            if (whole) {
                Label(output.name, inter(13f, 600), Modifier.weight(1f))
                if (output.current) Glyph(R.drawable.ic_check, 16.dp)
            } else {
                Label(output.name, inter(13f, 600), lines = 1)
            }
        }
    }
}
