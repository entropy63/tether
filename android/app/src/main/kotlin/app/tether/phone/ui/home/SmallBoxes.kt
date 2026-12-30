package app.tether.phone.ui.home

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.link.TimerAction
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.Tile
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/** "Projection" on half a row: which it is, and the four to choose from behind it. */
@Composable
internal fun SmallProjection(ui: HomeUi, modifier: Modifier, open: () -> Unit) {
    val now = projections.firstOrNull { it.first == ui.projection }
    OpenTile("Projection", now?.third ?: R.drawable.ic_extend, now?.second ?: "—", ui.enabled, false, modifier, open)
}

/** "Timer" on half a row: off, or the time that is left. */
@Composable
internal fun SmallTimer(ui: HomeUi, clock: HomeClock, modifier: Modifier, open: () -> Unit) {
    val timer = ui.timer
    val dim = modifier.alpha(if (ui.enabled) 1f else FADED)
    if (timer == null) {
        OpenTile("Timer", R.drawable.ic_clock, if (ui.enabled) "Off" else "—", ui.enabled, false, dim, open)
    } else {
        val then = if (timer.then == TimerAction.Sleep) "Sleeping in" else "Shutting down in"
        OpenTile(then, R.drawable.ic_clock, countdownText(secondsLeft(timer, ui.stateAt, clock)), ui.enabled, true, dim, open)
    }
}

/** It says how something is, as a half switch does, and a tap opens what it can be. */
@Composable
private fun OpenTile(
    title: String, icon: Int, now: String, enabled: Boolean, selected: Boolean, modifier: Modifier, open: () -> Unit,
) {
    val colors = LocalColors.current
    Tile(modifier, selected = selected, padding = PaddingValues(0.dp)) {
        Row(
            Modifier
                .clickable(enabled = enabled, role = Role.Button, onClickLabel = "Open", onClick = open)
                .weight(1f)
                .testTag("small $title")
                .padding(14.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Glyph(icon, 24.dp)
            Column(Modifier.weight(1f)) {
                TextUpTo {
                    Label(title, inter(12.5f, 650), color = if (selected) colors.onSelected else colors.muted, lines = 2)
                    Label(now, inter(15f, 700), Modifier.padding(top = 3.dp), lines = 2)
                }
            }
            // Larger text needs its room: "Projection" is one word.
            if (LocalDensity.current.fontScale <= 1.15f) Glyph(R.drawable.ic_chevron, 18.dp, colors.muted)
        }
    }
}
