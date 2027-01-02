package app.tether.phone.ui

import android.content.Context
import android.widget.Toast
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/** All that is said about stopping Tether in the background, wherever it is said. */
object StopWords {
    const val STOP = "Stop Tether in the background"
    const val WHY = "No sync, no notice, no waiting for your PC, until you turn it on again."
    const val QUESTION = "$STOP?"
    /** [downloads]: the PC has some to tell of. [camera]: this is the PC's camera, as far as its switch goes. */
    fun loss(downloads: Boolean, camera: Boolean) = "Until you turn it on again, these will not work: Find my phone, clipboard sync, " +
        "files from the PC, " + (if (downloads) "the notice of a finished download, " else "") +
        (if (camera) "the PC camera, " else "") +
        "and pausing this ${ThisDevice.word}'s sound from the PC.\n\n" +
        "Tether still controls your PC while it is open."
    const val YES = "Stop"
    const val NOW = "Tether is stopped in the background"
    const val ON = "Turn on again"
    /** Under the switches that wait for it. */
    const val WAITS = "Waits until you turn Tether on again."
    /** On a tile of Quick Settings. */
    const val TILE = "Stopped"
    /** To something shared to Tether. */
    val KEPT get() = "Kept on this ${ThisDevice.word}. $NOW."
}

/** In place of what a tile or an old notice would have done. */
fun sayStopped(context: Context) = Toast.makeText(context, StopWords.NOW, Toast.LENGTH_SHORT).show()

/** In Settings: the button and its question, or what it came to and the way back. */
@Composable
internal fun StopRow(stopped: Boolean, downloads: Boolean, camera: Boolean, set: (Boolean) -> Unit) {
    val colors = LocalColors.current
    var asking by rememberSaveable { mutableStateOf(false) }
    if (stopped) {
        TurnOnAgain(
            inter(14f, 650), colors.text, Modifier.padding(horizontal = 16.dp, vertical = 8.dp), { set(false) },
            Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        )
    } else {
        Row(
            Modifier
                .fillMaxWidth()
                .clickable(role = Role.Button) { asking = true }
                .padding(horizontal = 16.dp, vertical = 13.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Column(Modifier.weight(1f)) {
                Label(StopWords.STOP, inter(14f, 650))
                Label(StopWords.WHY, inter(12f, 450), Modifier.padding(top = 2.dp), colors.muted)
            }
            Glyph(R.drawable.ic_chevron, 20.dp, colors.muted)
        }
    }
    if (asking) {
        ConfirmSheet(
            R.drawable.ic_pause, StopWords.QUESTION, StopWords.loss(downloads, camera), StopWords.YES,
            onCancel = { asking = false },
            onConfirm = {
                asking = false
                set(true)
            },
            // One tap brings it all back.
            danger = false,
        )
    }
}

/** On Home, for as long as it lasts: one line with no box of its own. */
@Composable
internal fun StoppedLine(turnOn: () -> Unit, modifier: Modifier = Modifier) =
    TurnOnAgain(inter(13f, 450), LocalColors.current.muted, modifier, turnOn)

@Composable
private fun TurnOnAgain(
    words: TextStyle, ink: Color, modifier: Modifier, turnOn: () -> Unit,
    /** The button that was pressed is gone, so this is where a screen reader hears that it worked. */
    live: Modifier = Modifier,
) = GiveWay(
    12.dp,
    modifier.fillMaxWidth(),
    end = {
        Button(turnOn, Modifier.heightIn(min = 48.dp)) { Label(StopWords.ON, inter(13f, 700)) }
    },
) { Label(StopWords.NOW, words, live, ink) }
