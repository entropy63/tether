package app.tether.phone.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

enum class Tab(val label: String, val icon: Int) {
    Home("Home", R.drawable.ic_home),
    Clipboard("Clipboard", R.drawable.ic_clipboard),
    Keys("Keys & mouse", R.drawable.ic_keyboard),
    Stats("Stats", R.drawable.ic_chart),
}

/** The floating bar at the bottom. [selected] is `null` on a page that is none of them. */
@Composable
fun BottomBar(selected: Tab?, onSelect: (Tab) -> Unit, modifier: Modifier = Modifier) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(22.dp)
    Row(
        modifier
            .padding(start = 14.dp, end = 14.dp, top = 4.dp, bottom = 12.dp)
            .fillMaxWidth()
            .height(66.dp)
            .clip(shape)
            .background(colors.card)
            .border(1.dp, colors.line, shape)
            .selectableGroup(),
    ) {
        Tab.entries.forEach { tab ->
            val on = tab == selected
            Column(
                Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .selectable(selected = on, role = Role.Tab) { onSelect(tab) },
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(3.dp, Alignment.CenterVertically),
            ) {
                Glyph(tab.icon, 22.dp, if (on) colors.accent else colors.muted)
                TextUpTo(1.15f) {
                    Label(tab.label, inter(10.5f, 600), color = if (on) colors.text else colors.muted, lines = 1)
                }
            }
        }
    }
}
