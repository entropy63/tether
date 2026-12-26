package app.tether.phone.ui.screen

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.tether.phone.screen.PcScreen
import app.tether.phone.ui.Label
import app.tether.phone.ui.Sheet
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlin.math.pow

/** Where the box of a screen is drawn, in dp. */
data class ScreenBox(val screen: PcScreen, val x: Float, val y: Float, val width: Float, val height: Float)

/** What a finger needs. */
private const val LEAST = 48f

/** Whether the PC says how large [screens] are and where they stand. */
private fun standing(screens: List<PcScreen>) =
    screens.all { it.width > 0 && it.height > 0 } && screens.map { it.x to it.y }.distinct().size == screens.size

/**
 * Boxes for [screens] as Windows has them, at most [width] wide and about [tallest] high.
 * To scale, unless one would be too small to touch: then the large ones give way.
 */
fun place(screens: List<PcScreen>, width: Float, tallest: Float): List<ScreenBox> {
    if (screens.isEmpty()) return emptyList()
    if (!standing(screens)) {
        val each = maxOf(width / screens.size, LEAST)
        val high = (each * 9 / 16).coerceIn(LEAST, tallest)
        return screens.mapIndexed { i, screen -> ScreenBox(screen, i * each, 0f, each, high) }
    }
    val across = screens.map { it.x to it.x + it.width }
    val down = screens.map { it.y to it.y + it.height }
    fun length(of: List<Pair<Int, Int>>) = (of.maxOf { it.second } - of.minOf { it.first }).toFloat()
    val scale = minOf(width / length(across), tallest / length(down))
    val xs = axis(across, length(across) * scale, width)
    val ys = axis(down, length(down) * scale, tallest)
    return screens.mapIndexed { i, screen ->
        val (left, right) = across[i].let { xs.getValue(it.first) to xs.getValue(it.second) }
        val (top, bottom) = down[i].let { ys.getValue(it.first) to ys.getValue(it.second) }
        ScreenBox(screen, left, top, right - left, bottom - top)
    }
}

/**
 * Where each edge is drawn. The stretches between edges are flattened towards each other
 * until every one of [spans] is long enough; if that is not enough, the whole grows, no
 * more than it must and past [most] only when nothing else is left.
 */
private fun axis(spans: List<Pair<Int, Int>>, length: Float, most: Float): Map<Int, Float> {
    val edges = spans.flatMap { listOf(it.first, it.second) }.distinct().sorted()
    fun drawn(power: Float, total: Float): Map<Int, Float> {
        val parts = edges.zipWithNext { a, b -> (b - a).toFloat().pow(power) }
        val unit = total / parts.sum()
        return edges.zip(parts.runningFold(0f) { sum, part -> sum + part * unit }).toMap()
    }
    fun good(at: Map<Int, Float>) = spans.all { at.getValue(it.second) - at.getValue(it.first) >= LEAST - 0.05f }
    var total = length
    while (true) {
        for (tenth in 10 downTo 0) drawn(tenth / 10f, total).let { if (good(it)) return it }
        if (total >= most) return drawn(0f, LEAST * (edges.size - 1))
        total = minOf(total * 1.1f, most)
    }
}

@Composable
fun ScreenPickerSheet(screens: List<PcScreen>, shown: Int?, pick: (Int) -> Unit, onDismiss: () -> Unit) =
    Sheet(onDismiss) { ScreenPicker(screens, shown, pick) }

/** One box for each of [screens], placed as they stand on the desk. */
@Composable
fun ScreenPicker(screens: List<PcScreen>, shown: Int?, pick: (Int) -> Unit) {
    val hint = remember(screens) { (if (standing(screens)) "Placed as they are on your PC. " else "") + "Tap one." }
    Label("Screen to show", inter(19f, 750))
    Label(hint, inter(12f, 450, 1.4f), Modifier.padding(top = 4.dp, bottom = 14.dp), LocalColors.current.muted)
    // What stands left on the desk is drawn left, also where the phone's language runs from the right.
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) { Desk(screens, shown, pick) }
}

@Composable
private fun Desk(screens: List<PcScreen>, shown: Int?, pick: (Int) -> Unit) {
    BoxWithConstraints(Modifier.fillMaxWidth(), Alignment.TopCenter) {
        val room = maxWidth.value
        val boxes = remember(screens, room) { place(screens, room, 200f) }
        val wide = boxes.maxOfOrNull { it.x + it.width } ?: 0f
        val high = boxes.maxOfOrNull { it.y + it.height } ?: 0f
        // It slides only when there are more than fit side by side.
        Box(Modifier.horizontalScroll(rememberScrollState())) {
            Box(Modifier.size(wide.dp, high.dp).selectableGroup()) {
                boxes.forEach { box -> OneScreen(box, box.screen.id == shown) { pick(box.screen.id) } }
            }
        }
    }
}

@Composable
private fun OneScreen(box: ScreenBox, on: Boolean, onClick: () -> Unit) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(10.dp)
    val ink = if (on) colors.onSelected else colors.text
    Column(
        Modifier
            .offset(box.x.dp, box.y.dp)
            .size(box.width.dp, box.height.dp)
            .selectable(on, role = Role.RadioButton, onClick = onClick)
            .padding(3.dp)
            .clip(shape)
            .background(if (on) colors.selected else colors.raise)
            .border(if (on) 2.dp else 1.dp, if (on) colors.accent else colors.line, shape)
            .padding(2.dp),
        Arrangement.Center,
        Alignment.CenterHorizontally,
    ) {
        TextUpTo {
            val sized = box.screen.width > 0 && box.screen.height > 0
            // In a narrow box the size takes two lines.
            val narrow = box.width < 76f
            val text = inter(textSize(box, narrow, if (!sized || narrow) 3 else 2), 650, 1.35f)
            Label(box.screen.name, text, color = ink, align = TextAlign.Center, lines = if (sized) 1 else 2)
            if (sized) {
                val size = "${box.screen.width} ×${if (narrow) "\n" else " "}${box.screen.height}"
                Label(size, text, color = ink, align = TextAlign.Center, lines = 2)
            }
        }
    }
}

/** In sp: 12, or as much less as it takes to fit the size, or a short name, into [box]. */
@Composable
private fun textSize(box: ScreenBox, narrow: Boolean, lines: Int): Float {
    val scale = LocalDensity.current.fontScale
    // The widths of "2560 × 1440" and of "Screen 1", in letters' heights.
    val wide = (box.width - 10) / if (narrow) 4.6f else 6.6f
    val high = (box.height - 10) / (lines * 1.35f)
    return minOf(12f * scale, wide, high).coerceAtLeast(8f) / scale
}
