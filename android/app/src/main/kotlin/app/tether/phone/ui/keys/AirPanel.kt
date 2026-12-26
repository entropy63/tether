package app.tether.phone.ui.keys

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.input.AirClick
import app.tether.phone.input.AirMove
import app.tether.phone.input.AirSettings
import app.tether.phone.ui.Choice
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/** The settings of the air mouse, in the place of the touchpad's while it is on. The circle beside it works. */
@Composable
internal fun AirPanel(settings: AirSettings, change: (AirSettings) -> Unit, close: () -> Unit, modifier: Modifier) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(22.dp)
    Column(
        modifier
            .clip(shape)
            .background(colors.window)
            .border(1.dp, colors.line, shape)
            .testTag("air panel"),
    ) {
        PullToClose("Move the pointer", HEADING, close, under = 10.dp)
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, bottom = 14.dp),
        ) {
            Two(AirMove.entries, settings.move, { if (it == AirMove.Hold) "Hold" else "Toggle" }) {
                change(settings.copy(move = it))
            }
            Label("Click with", HEADING, Modifier.padding(top = 18.dp, bottom = 10.dp))
            Two(AirClick.entries, settings.click, { if (it == AirClick.Screen) "Screen" else "Volume buttons" }) {
                change(settings.copy(click = it))
            }
            WhatClicks(settings)
            Row(Modifier.padding(top = 18.dp), verticalAlignment = Alignment.CenterVertically) {
                Label("Speed", HEADING, Modifier.weight(1f))
                Label("${settings.speed}%", inter(14f, 700), color = colors.onSelected)
            }
            PercentSlider("Speed", "air speed", settings.speed) { change(settings.copy(speed = it)) }
        }
    }
}

private val HEADING = inter(14f, 650)

@Composable
private fun <T> Two(all: List<T>, chosen: T, name: (T) -> String, choose: (T) -> Unit) {
    Row(
        Modifier.fillMaxWidth().height(IntrinsicSize.Min).selectableGroup(),
        Arrangement.spacedBy(6.dp),
    ) {
        for (each in all) {
            Choice(each == chosen, { choose(each) }, Modifier.weight(1f).heightIn(min = 48.dp).fillMaxHeight()) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    if (each == chosen) Glyph(R.drawable.ic_check, 14.dp)
                    Label(name(each), inter(13f, 600), Modifier.weight(1f, fill = false), align = TextAlign.Center)
                }
            }
        }
    }
}

/** Which touch or button is which click. */
@Composable
private fun WhatClicks(settings: AirSettings) {
    val colors = LocalColors.current
    val rows = when {
        settings.click == AirClick.Volume -> listOf("Volume up" to "Left click", "Volume down" to "Right click")
        settings.move == AirMove.Hold -> listOf("Tap the circle" to "Left click", "Two fingers" to "Right click")
        else -> listOf("Tap beside the circle" to "Left click", "Two fingers" to "Right click")
    }
    BoxWithConstraints(
        Modifier
            .padding(top = 8.dp)
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(colors.card)
            .padding(horizontal = 14.dp, vertical = 11.dp)
            .testTag("what clicks")
            // Read out as it belongs together, not column by column.
            .semantics(mergeDescendants = true) {
                contentDescription = rows.joinToString(". ") { (what, click) -> "$what: $click" }
            },
    ) {
        val does = @Composable { text: String -> Label(text, inter(13f, 450), color = colors.muted) }
        // Large text on a narrow phone: one under the other.
        if (maxWidth / LocalDensity.current.fontScale < 225.dp) {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((what, click) in rows) Column {
                    Label(what, inter(13f, 650))
                    does(click)
                }
            }
        } else {
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    for ((what, _) in rows) Label(what, inter(13f, 650))
                }
                Column(verticalArrangement = Arrangement.spacedBy(3.dp)) { for ((_, click) in rows) does(click) }
            }
        }
    }
}
