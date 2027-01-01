package app.tether.phone.ui.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.Tile
import app.tether.phone.ui.TileTitle
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/** How Home is arranged. */
@Composable
internal fun HomeTile(wideSound: Boolean, edit: () -> Unit, setWideSound: (Boolean) -> Unit) {
    val colors = LocalColors.current
    Tile(Modifier.fillMaxWidth(), padding = PaddingValues(0.dp)) {
        Box(Modifier.padding(start = 16.dp, top = 14.dp)) { TileTitle("Home") }
        Row(
            Modifier
                .fillMaxWidth()
                .clickable(role = Role.Button, onClick = edit)
                .heightIn(min = 60.dp)
                .padding(horizontal = 16.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Words("Edit Home", "Move, resize and remove the boxes", Modifier.weight(1f))
            Glyph(R.drawable.ic_chevron, 18.dp, colors.muted)
        }
        Divider()
        Row(
            Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = 16.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Words("Music box", "\"Sound\" on Home, the same as resizing it there", Modifier.weight(1f))
            TextUpTo {
                Row(
                    Modifier
                        .clip(RoundedCornerShape(12.dp))
                        .background(colors.raise)
                        .padding(horizontal = 3.dp)
                        .selectableGroup()
                        .semantics { contentDescription = "Music box" },
                ) {
                    Size("Small", !wideSound) { setWideSound(false) }
                    Size("Wide", wideSound) { setWideSound(true) }
                }
            }
        }
    }
}

@Composable
internal fun Words(title: String, why: String, modifier: Modifier) {
    Column(modifier) {
        Label(title, inter(14f, 650))
        Label(why, inter(12f, 450), Modifier.padding(top = 2.dp), LocalColors.current.muted)
    }
}

/** One of a few short choices beside each other. */
@Composable
internal fun Size(name: String, on: Boolean, choose: () -> Unit) {
    val colors = LocalColors.current
    Box(
        Modifier
            .selectable(on, role = Role.RadioButton, onClick = choose)
            .heightIn(min = 48.dp)
            .padding(vertical = 3.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(if (on) colors.accent else colors.raise)
            .heightIn(min = 42.dp)
            .padding(horizontal = 13.dp),
        Alignment.Center,
    ) { Label(name, inter(12.5f, 700), color = if (on) colors.onAccent else colors.muted, lines = 1) }
}
