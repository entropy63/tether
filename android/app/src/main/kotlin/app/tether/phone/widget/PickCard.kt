package app.tether.phone.widget

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Choice
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/** Which action, or which two, a small widget holds. [save] says what the last button does. */
@Composable
fun PickCard(
    kind: SmallKind,
    initial: List<WidgetButton>,
    save: String,
    onCancel: () -> Unit,
    onSave: (List<WidgetButton>) -> Unit,
) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(28.dp)
    var picked by rememberSaveable { mutableStateOf(WidgetButtons.encode(initial)) }
    var full by rememberSaveable { mutableStateOf(false) }
    val chosen = picked.split(",").mapNotNull { name -> WidgetButton.entries.firstOrNull { it.name == name } }
    Column(
        Modifier
            .width(320.dp)
            .clip(shape)
            .background(colors.window)
            .border(1.dp, colors.line, shape)
            .verticalScroll(rememberScrollState())
            .padding(18.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Label(if (kind.holds == 1) "Choose an action" else "Choose one or two actions", inter(17f, 750))
        WidgetButton.entries.chunked(2).forEach { pair ->
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                pair.forEach { button ->
                    val on = button in chosen
                    Choice(
                        selected = on,
                        onClick = {
                            val next = when {
                                kind.holds == 1 -> listOf(button)
                                on -> chosen - button
                                chosen.size >= kind.holds -> null
                                else -> WidgetButton.entries.filter { it == button || it in chosen }
                            }
                            full = next == null
                            if (next != null) picked = WidgetButtons.encode(next)
                        },
                        role = if (kind.holds == 1) Role.RadioButton else Role.Checkbox,
                        modifier = Modifier.weight(1f).testTag("pick ${button.name}"),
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
        }
        if (full) Label("It holds two. Tap a chosen one first to take it off.", inter(12f, 550), color = colors.danger)
        Row(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(onCancel, Modifier.weight(1f), kind = ButtonKind.Secondary) { Label("Cancel", inter(13f, 700)) }
            Button(
                { if (chosen.isNotEmpty()) onSave(chosen) },
                Modifier.weight(1f),
                kind = if (chosen.isEmpty()) ButtonKind.Secondary else ButtonKind.Primary,
            ) { Label(save, inter(13f, 700)) }
        }
    }
}
