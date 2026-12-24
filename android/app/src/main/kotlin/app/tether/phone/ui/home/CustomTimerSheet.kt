package app.tether.phone.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Label
import app.tether.phone.ui.Sheet
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/** The longest timer the PC takes, one day. */
const val MAX_TIMER_MINUTES = 24 * 60

/** Minutes for the two boxes, or `null` if that is not 1 minute to 24 hours. */
fun customMinutes(hours: String, minutes: String): Int? {
    val h = if (hours.isBlank()) 0 else hours.toIntOrNull() ?: return null
    val m = if (minutes.isBlank()) 0 else minutes.toIntOrNull() ?: return null
    if (h !in 0..24 || m !in 0..MAX_TIMER_MINUTES) return null
    return (h * 60 + m).takeIf { it in 1..MAX_TIMER_MINUTES }
}

@Composable
fun CustomTimerSheet(start: Int, onCancel: () -> Unit, onChoose: (Int) -> Unit) {
    val colors = LocalColors.current
    var hours by rememberSaveable { mutableStateOf((start / 60).toString()) }
    var minutes by rememberSaveable { mutableStateOf((start % 60).toString()) }
    val chosen = customMinutes(hours, minutes)
    Sheet(onDismiss = onCancel) {
        Label("Custom timer", inter(20f, 700))
        Row(Modifier.padding(top = 16.dp, bottom = 20.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            NumberBox("Hours", hours, Modifier.weight(1f)) { hours = it }
            NumberBox("Minutes", minutes, Modifier.weight(1f)) { minutes = it }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Button(onCancel, Modifier.weight(1f).height(48.dp), radius = 14.dp) { Label("Cancel", inter(15f, 700)) }
            Button(
                onClick = { chosen?.let(onChoose) },
                enabled = chosen != null,
                kind = ButtonKind.Primary,
                radius = 14.dp,
                modifier = Modifier.weight(1f).height(48.dp),
            ) { Label("Set", inter(15f, 700)) }
        }
        if (chosen == null) {
            Label(
                "Choose from 1 minute to 24 hours.", inter(12.5f, 450),
                Modifier.padding(top = 10.dp), colors.muted,
            )
        }
    }
}

@Composable
private fun NumberBox(name: String, value: String, modifier: Modifier, onChange: (String) -> Unit) {
    val colors = LocalColors.current
    Column(modifier) {
        Label(name, inter(12.5f, 650), Modifier.padding(bottom = 6.dp), colors.muted)
        BasicTextField(
            value = value,
            onValueChange = { text -> if (text.length <= 4 && text.all(Char::isDigit)) onChange(text) },
            textStyle = inter(22f, 750).copy(color = colors.text, textAlign = TextAlign.Center),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
            singleLine = true,
            cursorBrush = SolidColor(colors.accent),
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(12.dp))
                .background(colors.raise)
                .padding(vertical = 14.dp)
                .semantics { contentDescription = name },
        )
    }
}
