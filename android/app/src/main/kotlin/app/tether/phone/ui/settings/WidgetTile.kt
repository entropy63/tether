package app.tether.phone.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Choice
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.Tile
import app.tether.phone.ui.TileTitle
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import app.tether.phone.widget.WidgetButton
import app.tether.phone.widget.WidgetButtons
import kotlinx.coroutines.delay

/** How long Android's "add widget" box gets before the steps by hand are shown. */
internal const val BOX_WAIT_MS = 1_500L

/**
 * The home screen widget: put it there, and pick its buttons. No tap here ends in
 * nothing: a button that cannot do what was asked says why.
 *
 * [placed]: widgets on the home screen now. [add] asks for one and says whether Android
 * took the question.
 */
@Composable
fun WidgetTile(
    chosen: List<WidgetButton>,
    placed: Int,
    add: () -> Boolean,
    toggle: (WidgetButton) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LocalColors.current
    var asked by rememberSaveable { mutableIntStateOf(0) }
    // How many there were when it was last asked for; -1 before that.
    var before by rememberSaveable { mutableIntStateOf(-1) }
    var byHand by rememberSaveable { mutableStateOf(false) }
    var refused by rememberSaveable { mutableStateOf<String?>(null) }
    /** The button that was last refused, so that the reason can stand next to it. */
    var tapped by rememberSaveable { mutableStateOf<WidgetButton?>(null) }
    LaunchedEffect(asked) {
        if (asked > 0 && !byHand) {
            delay(BOX_WAIT_MS)
            byHand = true
        }
    }
    val added = before >= 0 && placed > before
    Tile(modifier.fillMaxWidth()) {
        TileTitle("Home screen widget")
        Label(
            when {
                added -> "Added. It is on your home screen."
                placed > 0 -> "It is on your home screen."
                else -> "It is not on your home screen yet."
            },
            inter(13f, 550),
        )
        Button(
            {
                before = placed
                byHand = !add()
                asked++
            },
            Modifier.padding(top = 8.dp),
            kind = if (placed == 0) ButtonKind.Primary else ButtonKind.Secondary,
        ) { Label(if (placed == 0) "Add to home screen" else "Add another", inter(13f, 700)) }
        if (byHand && !added) {
            Label(
                "No box? Add it by hand: hold an empty spot on the home screen, tap Widgets, " +
                    "find Tether and drag it out.",
                inter(12.5f, 450, 1.4f),
                Modifier.padding(top = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
                colors.muted,
            )
        }
        Label(
            "Its buttons · ${chosen.size} of ${WidgetButtons.MAX}",
            inter(12.5f, 650), Modifier.padding(top = 14.dp, bottom = 8.dp), colors.muted,
        )
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            WidgetButton.entries.chunked(2).forEach { pair ->
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    pair.forEach { button ->
                        val on = button in chosen
                        val room = on || chosen.size < WidgetButtons.MAX
                        Choice(
                            selected = on,
                            onClick = {
                                tapped = button
                                refused = when {
                                    !room -> "The widget holds ${WidgetButtons.MAX}. " +
                                        "Tap a chosen button first to take it off."
                                    on && chosen.size == 1 -> "The widget needs at least one button."
                                    else -> null
                                }
                                if (refused == null) toggle(button)
                            },
                            role = Role.Checkbox,
                            modifier = Modifier.weight(1f).alpha(if (room) 1f else 0.42f)
                                .testTag("widget ${button.name}"),
                            padding = PaddingValues(horizontal = 10.dp, vertical = 8.dp),
                        ) {
                            Row(
                                Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(9.dp),
                            ) {
                                Glyph(button.icon, 18.dp)
                                Label(button.label, inter(13f, 600), lines = 2)
                            }
                        }
                    }
                }
                // Said right under the row that was tapped.
                refused?.let { why ->
                    if (pair.any { it == tapped }) {
                        Label(why, inter(12f, 550), color = colors.danger)
                    }
                }
            }
        }
    }
}
