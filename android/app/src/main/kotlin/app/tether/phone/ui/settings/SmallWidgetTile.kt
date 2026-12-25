package app.tether.phone.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Label
import app.tether.phone.ui.Tile
import app.tether.phone.ui.TileTitle
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import app.tether.phone.widget.PickCard
import app.tether.phone.widget.PlacedSmall
import app.tether.phone.widget.SmallKind
import app.tether.phone.widget.WidgetButton

/** The 1×1 and 2×1 widgets: add one with its actions, or change one that is there. */
@Composable
fun SmallWidgetTile(
    placed: List<PlacedSmall>,
    add: (SmallKind, List<WidgetButton>) -> Boolean,
    change: (Int, List<WidgetButton>) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LocalColors.current
    /** The kind being added, or the widget being changed. */
    var adding by rememberSaveable { mutableStateOf<SmallKind?>(null) }
    var changing by rememberSaveable { mutableStateOf<Int?>(null) }
    var byHand by rememberSaveable { mutableStateOf(false) }
    Tile(modifier.fillMaxWidth()) {
        TileTitle("Small widgets")
        Label("One action, or two, of your choice.", inter(13f, 550))
        Row(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            SmallKind.entries.forEach { kind ->
                Button({ adding = kind }, Modifier.weight(1f), kind = ButtonKind.Secondary) {
                    Label(if (kind == SmallKind.One) "Add 1×1" else "Add 2×1", inter(13f, 700))
                }
            }
        }
        if (byHand) {
            Label(
                "No box? Hold an empty spot on the home screen, tap Widgets, find Tether and drag " +
                    "the small one out. It asks for its actions then.",
                inter(12.5f, 450, 1.4f),
                Modifier.padding(top = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
                colors.muted,
            )
        }
        if (placed.isNotEmpty()) {
            Column(Modifier.padding(top = 10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                placed.forEach { widget ->
                    Row(
                        Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        val size = if (widget.kind == SmallKind.One) "1×1" else "2×1"
                        Label(
                            "$size · " + widget.buttons.joinToString(", ") { it.label },
                            inter(13f, 550), Modifier.weight(1f), lines = 2,
                        )
                        Button(
                            { changing = widget.id },
                            Modifier.testTag("change ${widget.id}"),
                            kind = ButtonKind.Secondary,
                        ) { Label("Change", inter(13f, 700)) }
                    }
                }
            }
        }
    }
    adding?.let { kind ->
        Dialog(onDismissRequest = { adding = null }) {
            PickCard(kind, kind.default, "Add", onCancel = { adding = null }) { chosen ->
                adding = null
                // Android puts its box over this; the words by hand wait underneath.
                byHand = !add(kind, chosen)
            }
        }
    }
    placed.firstOrNull { it.id == changing }?.let { widget ->
        Dialog(onDismissRequest = { changing = null }) {
            PickCard(widget.kind, widget.buttons, "Save", onCancel = { changing = null }) { chosen ->
                changing = null
                change(widget.id, chosen)
            }
        }
    }
}
