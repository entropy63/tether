package app.tether.phone.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

enum class Tab(val label: String, val icon: Int) {
    Home("Home", R.drawable.ic_home),
    Clipboard("Clipboard", R.drawable.ic_clipboard),
    Keys("Keys", R.drawable.ic_keyboard),
    Stats("Stats", R.drawable.ic_chart),
    Settings("Settings", R.drawable.ic_settings),
}

private val BarTop = 4.dp
private val BarHeight = 66.dp
private val BarBottom = 12.dp

/** How far above what the bar covers the fade starts. */
private val FadeAbove = 24.dp

/** How much of the bottom of a page is under the bar and Android's navigation; 0 with no bar. */
val LocalBottomCover = compositionLocalOf { 0.dp }

/**
 * A page that runs to the bottom edge of the screen, with the bar floating over it.
 * The page keeps [LocalBottomCover] free at the end of what it shows.
 */
@Composable
fun WithBottomBar(
    selected: Tab?,
    onSelect: (Tab) -> Unit,
    modifier: Modifier = Modifier,
    /** Not while the keyboard is up: it needs the room. */
    bar: Boolean = true,
    content: @Composable () -> Unit,
) {
    // Without the bar the keyboard may be sliding, and nothing here depends on how far it is.
    val navigation = if (bar) with(LocalDensity.current) { WindowInsets.safeDrawing.getBottom(this).toDp() } else 0.dp
    val cover = if (bar) BarTop + BarHeight + BarBottom + navigation else 0.dp
    Box(modifier.fillMaxSize()) {
        CompositionLocalProvider(LocalBottomCover provides cover, content = content)
        if (bar) {
            BottomBar(selected, onSelect, Modifier.align(Alignment.BottomCenter).padding(bottom = navigation))
        }
    }
}

/**
 * The page's own background, from nothing at the top to solid at the bottom edge, so that
 * what scrolls under the bar fades out. A page that scrolls puts it over its list and
 * under anything that floats above the bar. It only draws: touches go through it.
 */
@Composable
fun BoxScope.BottomFade(
    /** The height of an action row floating above the bar, which gets the fade behind it too. */
    row: Dp = 0.dp,
) {
    val cover = LocalBottomCover.current
    if (cover <= 0.dp) return
    val ground = LocalColors.current.window
    Box(
        Modifier
            .align(Alignment.BottomCenter)
            .fillMaxWidth()
            .height(cover + FadeAbove + row)
            .testTag("bottom fade")
            .drawBehind {
                fun at(fromBottom: Dp) = (1f - fromBottom.toPx() / size.height).coerceIn(0f, 1f)
                fun shade(alpha: Float) = ground.copy(alpha = alpha)
                val barTop = at(cover - BarTop)
                val barBottom = at(cover - BarTop - BarHeight)
                val stops = if (row > 0.dp) {
                    // Words in the row must stay easy to read.
                    arrayOf(
                        0f to shade(0f), at(cover + row) to shade(0.9f), barTop to shade(0.93f),
                        barBottom to shade(0.97f), 1f to shade(1f),
                    )
                } else {
                    arrayOf(
                        0f to shade(0f), barTop to shade(0.55f), at((cover - BarTop) - BarHeight / 2) to shade(0.8f),
                        barBottom to shade(0.94f), 1f to shade(1f),
                    )
                }
                drawRect(Brush.verticalGradient(*stops))
            },
    )
}

/** The floating bar at the bottom. [selected] is `null` on a page that is none of them. */
@Composable
fun BottomBar(selected: Tab?, onSelect: (Tab) -> Unit, modifier: Modifier = Modifier) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(22.dp)
    Row(
        modifier
            .padding(start = 14.dp, end = 14.dp, top = BarTop, bottom = BarBottom)
            .fillMaxWidth()
            .height(BarHeight)
            .testTag("bottom bar")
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
