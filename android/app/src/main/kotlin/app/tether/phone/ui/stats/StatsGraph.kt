package app.tether.phone.ui.stats

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.tether.phone.ui.Label
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/** Digits of one width, so that changing numbers do not shift what is around them. */
internal fun figures(size: Float, weight: Int) = inter(size, weight).copy(fontFeatureSettings = "tnum")

/** How much of a ring grows with the phone's font size: its number has to stay inside it. */
private const val RING_GROWS = 1.4f

/** Three quarters of a circle, as full as [percent] says, and the number in it. */
@Composable
internal fun Ring(percent: Int?, color: Color, high: Dp, modifier: Modifier = Modifier) {
    val colors = LocalColors.current
    val grown = high * LocalDensity.current.fontScale.coerceIn(1f, RING_GROWS)
    Box(
        modifier
            .size(grown)
            .drawWithCache {
                val wide = size.minDimension * 0.085f
                val around = size.minDimension * 0.42f
                val stroke = Stroke(wide, cap = StrokeCap.Round)
                val corner = Offset(size.width / 2 - around, size.height / 2 - around)
                val square = Size(around * 2, around * 2)
                onDrawBehind {
                    drawArc(colors.raise, 135f, 270f, false, corner, square, style = stroke)
                    if (percent != null && percent > 0) {
                        drawArc(color, 135f, 2.7f * percent, false, corner, square, style = stroke)
                    }
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        TextUpTo(RING_GROWS) {
            Label(percent?.let { "$it%" } ?: "\u2014", figures(high.value * 0.235f, 750), color = colors.text, lines = 1)
        }
    }
}

/** One line of a graph. */
internal class Curve(val line: Line, val color: Color)

/** Keeps the line and its dot off the edges, as part of the height. */
private const val EDGE = 0.04f

/**
 * The last minute, old at the left and now at the right, from 0 to [top]. It is drawn anew when
 * a reading came ([at]), and by nothing else.
 */
@Composable
internal fun Graph(
    history: StatsHistory,
    at: Long,
    curves: List<Curve>,
    top: Float,
    says: String?,
    modifier: Modifier = Modifier,
    /** The graph ends where its card does, so the dot has to stay inside. */
    toEdge: Boolean = false,
) {
    Spacer(
        modifier
            .semantics { says?.let { contentDescription = it } }
            // The paths are made here, once for each reading, and not in every frame.
            .drawWithCache {
                val dot = 3.5.dp.toPx()
                val right = if (toEdge) size.width - dot else size.width
                // The round corner of the card must not cut the dot of a low value.
                val foot = size.height - if (toEdge) 10.dp.toPx() else size.height * EDGE
                fun y(value: Float) = foot - (value / top).coerceIn(0f, 1f) * (foot - size.height * EDGE)
                val stroke = Stroke(2.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round)
                val drawn = curves.map { curve ->
                    val path = Path()
                    val area = Path()
                    var last = Float.NaN
                    fun close() {
                        if (last.isNaN()) return
                        area.lineTo(last, size.height)
                        area.close()
                    }
                    history.walk(
                        curve.line,
                        start = { x, value ->
                            close()
                            last = x * right
                            path.moveTo(last, y(value))
                            // One alone is a dot.
                            path.lineTo(last, y(value))
                            area.moveTo(last, size.height)
                            area.lineTo(last, y(value))
                        },
                        next = { x, value ->
                            last = x * right
                            path.lineTo(last, y(value))
                            area.lineTo(last, y(value))
                        },
                    )
                    val now = if (history.size == 0) Float.NaN else history.valueAt(curve.line, history.size - 1)
                    if (toEdge && !now.isNaN()) {
                        last = size.width
                        path.lineTo(last, y(now))
                        area.lineTo(last, y(now))
                    }
                    close()
                    val shade = Brush.verticalGradient(
                        listOf(curve.color.copy(alpha = 0.34f), curve.color.copy(alpha = 0f)),
                        startY = curve.line.most?.let(::y) ?: 0f, endY = size.height,
                    )
                    Drawn(path, area, shade, curve.color, if (now.isNaN()) null else Offset(right, y(now)))
                }
                onDrawBehind {
                    for (i in drawn.indices) {
                        val each = drawn[i]
                        drawPath(each.area, each.shade)
                        drawPath(each.path, each.color, style = stroke)
                        each.now?.let { drawCircle(each.color, dot, it) }
                    }
                }
            },
    )
}

private class Drawn(val path: Path, val area: Path, val shade: Brush, val color: Color, val now: Offset?)
