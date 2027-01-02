package app.tether.phone.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasurePolicy
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.layoutId
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.isTraversalGroup
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.traversalIndex
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.offset
import app.tether.phone.R
import app.tether.phone.ui.home.StatusDot
import app.tether.phone.ui.home.statusColor
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/** What the side bar says of the PC in use. */
@Immutable
data class BarPc(
    val name: String,
    val status: String,
    val dot: StatusDot,
    /** Opens the list of PCs. `null` with one PC: there is nothing to choose, and no arrow. */
    val choose: (() -> Unit)? = null,
)

/** The PC's name and state are in the side bar just now: a page does not say them once more under its title. */
val LocalPcInBar = compositionLocalOf { false }

private val TOP = 6.dp
private val BOTTOM = 12.dp
private val LEAST_BOTTOM = 4.dp
private val WIDE = 80.dp
private val LEFT = SIDE_BAR - WIDE

/** In a lower bar there is no button for talking: the tabs would stand too near to it. */
private val TALK_FROM = 500.dp

private val TAB_LEAST = 48.dp
private val TAB_MOST = 64.dp

/**
 * The same tabs as in the [BottomBar], at the side of a window that is wider than high: the PC's name on top,
 * [talk] below. Where it is too low for all of that the button goes, then the tabs move together, and where not
 * even they have room they scroll.
 */
@Composable
fun SideBar(
    selected: Tab?,
    onSelect: (Tab) -> Unit,
    modifier: Modifier = Modifier,
    pc: BarPc? = null,
    /** The button for talking, once there is one: 52 dp. */
    talk: (@Composable () -> Unit)? = null,
) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(22.dp)
    val scroll = rememberScrollState()
    // Only where it is too low: else a screen reader would offer to scroll what does not.
    val scrolls by remember { derivedStateOf { scroll.maxValue > 0 } }
    Box(
        modifier
            .padding(start = LEFT, top = TOP)
            .aboveEnd()
            .width(WIDE)
            .fillMaxHeight()
            .testTag("side bar")
            // All of the bar, and then all of the page: else a screen reader goes from one to the other, line by line.
            .semantics {
                isTraversalGroup = true
                traversalIndex = -1f
            }
            .clip(shape)
            .background(colors.card)
            .border(1.dp, colors.line, shape)
            .verticalScroll(scroll, enabled = scrolls),
        // The parts are to know how high the bar is.
        propagateMinConstraints = true,
    ) {
        Layout(
            {
                if (pc != null) Box(Modifier.layoutId(Part.Pc), Alignment.Center) { PcName(pc) }
                Column(Modifier.layoutId(Part.Tabs).selectableGroup()) {
                    Tab.entries.forEach { tab ->
                        BarTab(tab, tab == selected, Modifier.weight(1f).fillMaxWidth(), onSelect)
                    }
                }
                if (talk != null) Box(Modifier.layoutId(Part.Talk), Alignment.Center) { talk() }
            },
            measurePolicy = Parts,
        )
    }
}

/** As near to the end of the screen as to its side. Android's bar there is clear already, and counts for some of it. */
@Composable
private fun Modifier.aboveEnd(): Modifier {
    val around = WindowInsets.safeDrawing
    // Read only here: the keyboard slides, and nothing is composed for it.
    return layout { measurable, constraints ->
        val bottom = maxOf(BOTTOM.roundToPx() - around.getBottom(this), LEAST_BOTTOM.roundToPx())
        val bar = measurable.measure(constraints.offset(vertical = -bottom))
        layout(bar.width, bar.height + bottom) { bar.place(0, 0) }
    }
}

@Composable
private fun PcName(pc: BarPc) {
    val colors = LocalColors.current
    val choose = pc.choose
    val button = if (choose == null) Modifier.semantics(mergeDescendants = true) {}
    else Modifier.clickable(role = Role.Button, onClickLabel = "Change PC", onClick = choose).heightIn(min = TAB_LEAST)
    Column(
        button.fillMaxWidth().padding(horizontal = 5.dp, vertical = 4.dp).testTag("pc in bar"),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
    ) {
        TextUpTo(1.15f) {
            Label(pc.name, inter(12.5f, 700), align = TextAlign.Center, lines = 2)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                Dot(statusColor(pc.dot))
                Label(
                    pc.status, inter(11f, 500, 1.2f), Modifier.weight(1f, fill = false), colors.muted,
                    align = TextAlign.Center, lines = 2,
                )
                if (choose != null) Glyph(R.drawable.ic_down, 13.dp, colors.muted)
            }
        }
    }
}

private enum class Part { Pc, Tabs, Talk }

/** The tabs are in the middle of the bar as long as the name and the button leave that to them. */
private object Parts : MeasurePolicy {
    override fun MeasureScope.measure(measurables: List<Measurable>, constraints: Constraints): MeasureResult {
        val wide = constraints.maxWidth
        val each = Constraints(minWidth = wide, maxWidth = wide)
        // Within what scrolls: the least height is that of the bar.
        val high = constraints.minHeight
        val count = Tab.entries.size
        val least = TAB_LEAST.roundToPx()
        fun part(which: Part) = measurables.firstOrNull { it.layoutId == which }?.measure(each)

        val name = part(Part.Pc)
        val around = 6.dp.roundToPx()
        val aboveLeast = (name?.height ?: 0) + around
        // With air over the name where there is some.
        val air = (high - aboveLeast - around - count * least).coerceIn(0, 8.dp.roundToPx())
        val above = aboveLeast + if (name == null) 0 else air
        val button = if (high < TALK_FROM.roundToPx()) null else part(Part.Talk)
            ?.takeIf { above + it.height + around * 3 + count * least <= high }
        val below = around + if (button == null) 0 else button.height + around * 2

        val tab = ((high - above - below) / count).coerceIn(least, TAB_MOST.roundToPx())
        val tabs = measurables.first { it.layoutId == Part.Tabs }.measure(Constraints.fixed(wide, tab * count))
        val all = maxOf(high, above + tabs.height + below)
        return layout(wide, all) {
            name?.place(0, above - name.height)
            tabs.place(0, ((all - tabs.height) / 2).coerceIn(above, all - below - tabs.height))
            button?.place(0, all - around * 2 - button.height)
        }
    }
}
