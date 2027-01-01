package app.tether.phone.ui

import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasurePolicy
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.constrainWidth

/**
 * [start], [words] and [end] beside each other, as in a `Row` where the words take what is left. Where their
 * longest word has no room so, they stand under each other: large text then breaks no word in two. Each of
 * the three is one thing to lay out.
 */
@Composable
internal fun GiveWay(
    gap: Dp,
    modifier: Modifier = Modifier,
    start: (@Composable () -> Unit)? = null,
    end: (@Composable () -> Unit)? = null,
    words: @Composable () -> Unit,
) = Layout(
    {
        start?.invoke()
        words()
        end?.invoke()
    },
    modifier,
    GiveWayPolicy(gap, if (start == null) 0 else 1),
)

/** [words]: which of the parts they are. */
private data class GiveWayPolicy(val gap: Dp, val words: Int) : MeasurePolicy {
    /** What is left for the words beside the others; `null` if their longest one is wider. */
    private fun Density.room(parts: List<IntrinsicMeasurable>, width: Int): Int? {
        val others = parts.filterIndexed { i, _ -> i != words }
            .sumOf { it.maxIntrinsicWidth(Constraints.Infinity) + gap.roundToPx() }
        if (width == Constraints.Infinity) return parts[words].maxIntrinsicWidth(Constraints.Infinity)
        return (width - others).takeIf { it >= parts[words].minIntrinsicWidth(Constraints.Infinity) }
    }

    override fun MeasureScope.measure(measurables: List<Measurable>, constraints: Constraints): MeasureResult {
        val gap = gap.roundToPx()
        val room = room(measurables, constraints.maxWidth)
        if (room == null) {
            val all = measurables.map { it.measure(Constraints(maxWidth = constraints.maxWidth)) }
            val needs = all.sumOf { it.height } + gap * (all.size - 1)
            val high = constraints.constrainHeight(needs)
            return layout(constraints.maxWidth, high) {
                var y = (high - needs).coerceAtLeast(0) / 2
                all.forEach {
                    it.placeRelative(0, y)
                    y += it.height + gap
                }
            }
        }
        val all = measurables.mapIndexed { i, part ->
            part.measure(if (i == words) Constraints(minWidth = room, maxWidth = room) else Constraints())
        }
        val high = constraints.constrainHeight(all.maxOf { it.height })
        return layout(constraints.constrainWidth(all.sumOf { it.width } + gap * (all.size - 1)), high) {
            var x = 0
            all.forEach {
                it.placeRelative(x, Alignment.CenterVertically.align(it.height, high))
                x += it.width + gap
            }
        }
    }

    private fun Density.height(parts: List<IntrinsicMeasurable>, width: Int): Int {
        val room = room(parts, width)
            ?: return parts.sumOf { it.maxIntrinsicHeight(width) } + gap.roundToPx() * (parts.size - 1)
        return parts.withIndex().maxOf { (i, part) ->
            part.maxIntrinsicHeight(if (i == words) room else Constraints.Infinity)
        }
    }

    override fun IntrinsicMeasureScope.minIntrinsicHeight(measurables: List<IntrinsicMeasurable>, width: Int) =
        height(measurables, width)

    override fun IntrinsicMeasureScope.maxIntrinsicHeight(measurables: List<IntrinsicMeasurable>, width: Int) =
        height(measurables, width)

    override fun IntrinsicMeasureScope.minIntrinsicWidth(measurables: List<IntrinsicMeasurable>, height: Int) =
        measurables.maxOf { it.minIntrinsicWidth(height) }

    override fun IntrinsicMeasureScope.maxIntrinsicWidth(measurables: List<IntrinsicMeasurable>, height: Int) =
        measurables.sumOf { it.maxIntrinsicWidth(height) } + gap.roundToPx() * (measurables.size - 1)
}
