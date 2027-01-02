package app.tether.phone.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import app.tether.phone.link.isAwayAddress
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Label
import app.tether.phone.ui.ThisDevice
import app.tether.phone.ui.Tile
import app.tether.phone.ui.TileTitle
import app.tether.phone.ui.clip.Field
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/**
 * Where the PC is away from home. [fromPc] is what the PC has named; [byHand] what was
 * entered here, which [save] replaces (empty removes it).
 */
@Composable
fun AwayTile(fromPc: List<String>, byHand: String, save: (String) -> Unit) {
    val colors = LocalColors.current
    var text by rememberSaveable(byHand) { mutableStateOf(byHand) }
    var wrong by rememberSaveable { mutableStateOf(false) }
    Tile(Modifier.fillMaxWidth()) {
        TileTitle("Away from home")
        Label("With Tailscale on the PC and this ${ThisDevice.word}, Tether reaches your PC over any network.", inter(13f, 500, 1.4f))
        Label(
            if (fromPc.isEmpty()) "Your PC has not given an away address yet. It does when both are up to date and connected."
            else "From your PC: " + fromPc.joinToString(", "),
            inter(12.5f, 450, 1.4f), Modifier.padding(top = 8.dp), colors.muted,
        )
        Row(
            Modifier.padding(top = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Field(
                text, { text = it; wrong = false }, "Tailscale address or name",
                Modifier.weight(1f), fill = colors.raise,
            )
            Button({
                val entered = text.trim()
                if (entered.isEmpty() || isAwayAddress(entered)) {
                    wrong = false
                    text = entered
                    save(entered)
                } else {
                    wrong = true
                }
            }, kind = ButtonKind.Primary, enabled = text.trim() != byHand) { Label("Save", inter(13f, 700)) }
        }
        if (wrong) {
            Label(
                "Enter the PC's Tailscale address (starts with 100.) or its name.",
                inter(12.5f, 550, 1.4f), Modifier.padding(top = 8.dp), colors.warn,
            )
        }
        Label(
            "Away from home: a sleeping PC can only be woken through another computer, and on mobile " +
                "data copied pictures wait for Wi-Fi unless you share them to Tether.",
            inter(12.5f, 450, 1.4f), Modifier.padding(top = 10.dp), colors.muted,
        )
    }
}
