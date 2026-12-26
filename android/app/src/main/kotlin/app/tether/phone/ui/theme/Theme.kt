@file:OptIn(androidx.compose.ui.text.ExperimentalTextApi::class)

package app.tether.phone.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import app.tether.phone.R
import app.tether.phone.data.ThemeChoice

/** The colours of design.md, "Midnight". */
@Immutable
data class TetherColors(
    val dark: Boolean,
    val window: Color,
    val card: Color,
    val raise: Color,
    val line: Color,
    val text: Color,
    val muted: Color,
    val accent: Color,
    val onAccent: Color,
    val selected: Color,
    val onSelected: Color,
    val icon: Color,
    val ok: Color,
    val warn: Color,
    /** Behind [warn] text: the sync-off chip and banner. */
    val warnFill: Color,
    val danger: Color,
    val dangerFill: Color,
    /** Text on a solid danger button. */
    val onDanger: Color,
)

val DarkColors = TetherColors(
    dark = true,
    window = Color(0xFF0E1428),
    card = Color(0xFF151C38),
    raise = Color(0xFF1D2547),
    line = Color(0xFF2A3360),
    text = Color(0xFFEEF1FF),
    muted = Color(0xFFA9B3DE),
    accent = Color(0xFF8F82FF),
    onAccent = Color(0xFF0A0F25),
    selected = Color(0xFF262D66),
    onSelected = Color(0xFFD3CEFF),
    icon = Color(0xFF46D6EA),
    ok = Color(0xFF34D399),
    warn = Color(0xFFFBBF24),
    warnFill = Color(0xFF3A2F12),
    danger = Color(0xFFFF8FA0),
    dangerFill = Color(0xFF3A1F2C),
    onDanger = Color(0xFF2A0A12),
)

/** [DarkColors] for a screen that is off where it is black. */
val BlackColors = DarkColors.copy(
    window = Color(0xFF000000),
    card = Color(0xFF0B0D18),
    raise = Color(0xFF151626),
    line = Color(0xFF242542),
    selected = Color(0xFF1F1D46),
    warnFill = Color(0xFF2A2208),
    dangerFill = Color(0xFF2B141E),
)

val LightColors = TetherColors(
    dark = false,
    window = Color(0xFFF3F5FC),
    card = Color(0xFFFFFFFF),
    raise = Color(0xFFE9EDF8),
    line = Color(0xFFD3D9EC),
    text = Color(0xFF141A33),
    muted = Color(0xFF4F5A80),
    accent = Color(0xFF5B4DE0),
    onAccent = Color(0xFFFFFFFF),
    selected = Color(0xFFE4E1FF),
    onSelected = Color(0xFF3A2FB0),
    icon = Color(0xFF0A7F98),
    ok = Color(0xFF17803D),
    warn = Color(0xFF8A5A00),
    warnFill = Color(0xFFFFF1CC),
    danger = Color(0xFFC62A47),
    dangerFill = Color(0xFFFDE8EC),
    // White, not the dark mock's near-black: that would be hard to read on this red.
    onDanger = Color(0xFFFFFFFF),
)

val LocalColors = staticCompositionLocalOf { DarkColors }

/** What this choice looks like. Black comes only by choice, never with the system's night. */
fun ThemeChoice.colors(night: Boolean): TetherColors = when (this) {
    ThemeChoice.System -> if (night) DarkColors else LightColors
    ThemeChoice.Dark -> DarkColors
    ThemeChoice.Black -> BlackColors
    ThemeChoice.Light -> LightColors
}

@Composable
fun ThemeChoice.colors(): TetherColors = colors(isSystemInDarkTheme())

private val Inter = FontFamily(
    listOf(400, 450, 500, 550, 600, 650, 700, 750, 800).map {
        Font(R.font.inter, FontWeight(it), variationSettings = FontVariation.Settings(FontVariation.weight(it)))
    },
)

/** Inter at a size and weight from design.md, with the mock's normal line height. */
fun inter(size: Float, weight: Int, lineHeight: Float = 1.22f, spacing: TextUnit = 0.em): TextStyle = TextStyle(
    fontFamily = Inter,
    fontWeight = FontWeight(weight),
    fontSize = size.sp,
    lineHeight = (size * lineHeight).sp,
    letterSpacing = spacing,
)

@Composable
fun TetherTheme(colors: TetherColors, content: @Composable () -> Unit) {
    // Material is only used for the slider and the sheets; give it the same colours.
    val scheme = (if (colors.dark) darkColorScheme() else lightColorScheme()).copy(
        primary = colors.accent,
        onPrimary = colors.onAccent,
        background = colors.window,
        onBackground = colors.text,
        surface = colors.window,
        onSurface = colors.text,
        surfaceContainerLow = colors.window,
        outline = colors.line,
    )
    MaterialTheme(colorScheme = scheme) {
        CompositionLocalProvider(
            LocalColors provides colors,
            LocalContentColor provides colors.text,
            content = content,
        )
    }
}
