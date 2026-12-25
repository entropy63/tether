package app.tether.phone.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

@Composable
fun Glyph(id: Int, size: Dp = 22.dp, tint: Color = LocalContentColor.current, description: String? = null) {
    Icon(painterResource(id), contentDescription = description, modifier = Modifier.size(size), tint = tint)
}

@Composable
fun Label(
    text: String,
    style: TextStyle,
    modifier: Modifier = Modifier,
    color: Color = LocalContentColor.current,
    align: TextAlign? = null,
    lines: Int = Int.MAX_VALUE,
) {
    Text(
        text,
        modifier = modifier,
        color = color,
        style = style,
        textAlign = align,
        maxLines = lines,
        overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
    )
}

/** For controls that share a row: their text grows with the phone's font size only up to [most]. */
@Composable
fun TextUpTo(most: Float = 1.3f, content: @Composable () -> Unit) {
    val density = LocalDensity.current
    CompositionLocalProvider(
        LocalDensity provides Density(density.density, minOf(density.fontScale, most)),
        content = content,
    )
}

/** A card one lightness step above the window. Selected: fill plus accent border. */
@Composable
fun Tile(
    modifier: Modifier = Modifier,
    selected: Boolean = false,
    padding: PaddingValues = PaddingValues(14.dp),
    content: @Composable ColumnScope.() -> Unit,
) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(18.dp)
    Column(
        modifier
            .clip(shape)
            .background(if (selected) colors.selected else colors.card)
            .then(if (selected) Modifier.border(1.5.dp, colors.accent, shape) else Modifier)
            .padding(padding),
        content = content,
    )
}

@Composable
fun TileTitle(text: String, color: Color = LocalColors.current.muted) {
    Label(text, inter(12.5f, 650), Modifier.padding(bottom = 10.dp), color)
}

/** An option in a set: off is raise, on is the selected fill with an accent border. */
@Composable
fun Choice(
    selected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    padding: PaddingValues = PaddingValues(horizontal = 4.dp, vertical = 9.dp),
    contentColor: Color = LocalColors.current.text,
    role: Role = Role.RadioButton,
    content: @Composable () -> Unit,
) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(11.dp)
    Box(
        modifier
            .defaultMinSize(minHeight = 40.dp)
            .clip(shape)
            .background(if (selected) colors.selected else colors.raise)
            .border(1.5.dp, if (selected) colors.accent else Color.Transparent, shape)
            .selectable(selected = selected, enabled = enabled, role = role, onClick = onClick)
            .padding(padding),
        contentAlignment = Alignment.Center,
    ) {
        androidx.compose.runtime.CompositionLocalProvider(
            LocalContentColor provides if (selected) colors.onSelected else contentColor,
            content = content,
        )
    }
}

enum class ButtonKind { Primary, Secondary, Danger, DangerSolid }

@Composable
fun Button(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    kind: ButtonKind = ButtonKind.Secondary,
    enabled: Boolean = true,
    radius: Dp = 9.dp,
    padding: PaddingValues = PaddingValues(horizontal = 14.dp, vertical = 8.dp),
    content: @Composable RowScope.() -> Unit,
) {
    val colors = LocalColors.current
    val (fill, ink) = when (kind) {
        ButtonKind.Primary -> colors.accent to colors.onAccent
        ButtonKind.Secondary -> colors.raise to colors.text
        ButtonKind.Danger -> colors.dangerFill to colors.danger
        ButtonKind.DangerSolid -> colors.danger to colors.onDanger
    }
    Row(
        modifier
            .defaultMinSize(minHeight = 40.dp)
            .clip(RoundedCornerShape(radius))
            .background(fill)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(padding),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        androidx.compose.runtime.CompositionLocalProvider(LocalContentColor provides ink) { content() }
    }
}

/** The design's switch. The whole row around it takes the tap, so this only draws. */
@Composable
fun SwitchKnob(on: Boolean, modifier: Modifier = Modifier) {
    val colors = LocalColors.current
    Box(
        modifier
            .size(width = 46.dp, height = 26.dp)
            .clip(CircleShape)
            .background(if (on) colors.accent else colors.raise)
            .border(BorderStroke(1.5.dp, if (on) colors.accent else colors.line), CircleShape),
    ) {
        Box(
            Modifier
                .offset(x = if (on) 24.dp else 5.dp, y = 4.5.dp)
                .size(17.dp)
                .clip(CircleShape)
                .background(if (on) Color.White else colors.muted),
        )
    }
}

fun Modifier.dashedBorder(color: Color, radius: Dp, width: Dp = 1.dp): Modifier = drawBehind {
    val stroke = width.toPx()
    drawRoundRect(
        color = color,
        topLeft = Offset(stroke / 2, stroke / 2),
        size = Size(size.width - stroke, size.height - stroke),
        cornerRadius = CornerRadius(radius.toPx()),
        style = Stroke(stroke, pathEffect = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 3.dp.toPx()))),
    )
}

@Composable
fun Dot(color: Color, modifier: Modifier = Modifier) {
    Box(modifier.size(7.dp).clip(CircleShape).background(color))
}
