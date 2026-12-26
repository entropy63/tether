package app.tether.phone.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.tether.phone.ui.theme.inter

/** The title of a page. The same on all of them: it is not to jump from one to the next. */
internal val PAGE_TITLE = inter(20f, 750)

/** The top of a page, without the page's own edge: the row and what is left free above and below it. */
internal val HEADER_TOP = 4.dp
internal val HEADER_HIGH = 40.dp
internal val HEADER_UNDER = 8.dp
/** Where the row holds only text, which is far from its edges already. */
internal val HEADER_UNDER_TEXT = 3.dp

/** What a finger needs. */
private val TOUCH = 48.dp

/** The row with the title of a page. It grows only with very large text. */
@Composable
internal fun PageHeader(
    modifier: Modifier = Modifier,
    /** Besides the page's own edge. */
    sides: Dp = 4.dp,
    gap: Dp = 0.dp,
    under: Dp = HEADER_UNDER,
    /** What the page puts under everything on it, also under this. */
    spaced: Dp = 0.dp,
    content: @Composable RowScope.() -> Unit,
) {
    Row(
        modifier
            .fillMaxWidth()
            .padding(horizontal = sides)
            .layout { measurable, constraints ->
                val row = measurable.measure(
                    constraints.copy(minHeight = HEADER_HIGH.roundToPx(), maxHeight = Constraints.Infinity),
                )
                val top = HEADER_TOP.roundToPx()
                layout(row.width, top + row.height + (under - spaced).roundToPx()) { row.place(0, top) }
            }
            .testTag("header"),
        Arrangement.spacedBy(gap),
        Alignment.CenterVertically,
        content,
    )
}

/**
 * For something in the row that takes a finger on 48 dp: the row gives it 40, and the rest lies
 * over the free room around it. With [sides] also to the left and right.
 */
internal fun Modifier.touchAround(sides: Boolean = false) = layout { measurable, constraints ->
    val all = measurable.measure(constraints.copy(minWidth = 0, minHeight = 0, maxHeight = Constraints.Infinity))
    val over = (TOUCH - HEADER_HIGH).roundToPx()
    val aside = if (sides) over else 0
    layout((all.width - aside).coerceAtLeast(0), (all.height - over).coerceAtLeast(0)) { all.place(-aside / 2, -over / 2) }
}

/** The ground of the small text at the right: the PC's name, or how it goes. */
internal fun Modifier.headerChip(color: Color) =
    clip(CircleShape).background(color).padding(horizontal = 12.dp, vertical = 5.dp)
