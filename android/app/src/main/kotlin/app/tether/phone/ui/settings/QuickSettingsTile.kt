package app.tether.phone.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import app.tether.phone.quick.QuickTile
import app.tether.phone.ui.Button
import app.tether.phone.ui.Label
import app.tether.phone.ui.Tile
import app.tether.phone.ui.TileTitle
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/** Puts the two switches into the panel that is swiped down from the top. */
@Composable
fun QuickSettingsTile(said: String?, add: (QuickTile) -> Unit) {
    val colors = LocalColors.current
    Tile(Modifier.fillMaxWidth()) {
        TileTitle("Quick Settings")
        QuickTile.entries.forEach { tile ->
            Row(
                Modifier.padding(vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Label(tile.name(LocalContext.current), inter(14f, 550), Modifier.weight(1f))
                Button({ add(tile) }, Modifier.testTag("add ${tile.name}")) { Label("Add", inter(13f, 700)) }
            }
        }
        Label(
            said ?: "Switches you can reach by swiping down from the top.",
            inter(12f, 450), Modifier.padding(top = 4.dp), colors.muted,
        )
    }
}
