package app.tether.phone.ui.stats

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.FlowRowScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.tether.phone.link.PcStats
import app.tether.phone.ui.Dot
import app.tether.phone.ui.Label
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherColors
import app.tether.phone.ui.theme.inter
import kotlin.math.roundToInt
import kotlin.math.roundToLong

/** One card. Large: with the graph below the rest, from edge to edge of the card. */
internal typealias StatsCard = @Composable (modifier: Modifier, large: Boolean) -> Unit

/** Everything the PC told, in the order of the page. */
internal fun cards(stats: PcStats, history: StatsHistory, temperature: Boolean): List<StatsCard> = buildList {
    var card = 0
    gauges(stats, history.levels()).forEach { gauge ->
        val line = when (gauge.part) {
            Part.Processor -> history.processor
            Part.Memory -> history.memory
            Part.Graphics -> history.cards.getOrNull(card++)?.load
        }
        add { modifier, large -> GaugeCard(gauge, line, history, modifier, large) }
    }
    val heats = if (temperature) heats(stats, history) else emptyList()
    if (heats.isNotEmpty()) add { modifier, large -> TemperatureCard(heats, history, modifier, large) }
    if (stats.netDown != null || stats.netUp != null || history.down.most != null || history.up.most != null) {
        add { modifier, large -> NetworkCard(stats, history, modifier, large) }
    }
    val disks = diskRows(stats)
    if (disks.isNotEmpty()) add { modifier, large -> DisksCard(disks, modifier, large) }
}

/** The ground of every card. A large one keeps the sides itself, as its graph has none. */
@Composable
private fun Card(modifier: Modifier, large: Boolean, content: @Composable ColumnScope.() -> Unit) {
    Column(
        modifier
            .clip(RoundedCornerShape(16.dp))
            .background(LocalColors.current.card)
            // Read out as one: what it is, how much, and the rest.
            .semantics(mergeDescendants = true) {}
            .then(if (large) Modifier.padding(top = 20.dp) else Modifier.padding(14.dp)),
        // Beside a higher card the graph stays at the foot of this one.
        verticalArrangement = Arrangement.SpaceBetween,
        content = content,
    )
}

private val LARGE_SIDES = 22.dp

/** The graph at the foot of a large card. */
@Composable
private fun ColumnScope.LargeGraph(
    history: StatsHistory, curves: List<Curve>, top: Float, says: String?, most: Dp,
) {
    Box(Modifier.weight(1f).fillMaxWidth().padding(top = 12.dp), Alignment.BottomCenter) {
        Graph(
            history, history.end, curves, top, says,
            Modifier.fillMaxWidth().heightIn(min = 90.dp, max = most).fillMaxHeight(), toEdge = true,
        )
    }
}

@Composable
private fun Title(text: String, large: Boolean, modifier: Modifier = Modifier) {
    Label(text, inter(if (large) 17f else 13f, 650), modifier, LocalColors.current.muted)
}

@Composable
private fun Detail(text: String, large: Boolean, modifier: Modifier = Modifier, lines: Int = Int.MAX_VALUE) {
    Label(text, figures(if (large) 14.5f else 12f, 450), modifier, LocalColors.current.muted, lines = lines)
}

@Composable
private fun GaugeCard(gauge: Gauge, line: Line?, history: StatsHistory, modifier: Modifier, large: Boolean) {
    val colors = LocalColors.current
    val color = when (gauge.level) {
        HeatLevel.Normal -> colors.accent
        HeatLevel.Hot -> colors.warn
        HeatLevel.VeryHot -> colors.danger
    }
    val curves = listOfNotNull(line?.let { Curve(it, color) })
    val says = line?.most?.let { "Last minute, at most ${it.roundToInt()}%" }
    Card(modifier, large) {
        Row(
            if (large) Modifier.padding(horizontal = LARGE_SIDES) else Modifier,
            horizontalArrangement = Arrangement.spacedBy(16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Ring(gauge.percent, color, if (large) 84.dp else 92.dp)
            Column(Modifier.weight(1f)) {
                // The badge goes below the title where the text is too large for both.
                FlowRow(
                    Modifier.fillMaxWidth().heightIn(min = 21.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                    itemVerticalAlignment = Alignment.CenterVertically,
                ) {
                    if (large) Label(gauge.title, inter(19f, 650), color = colors.text) else Title(gauge.title, false)
                    gauge.badge?.let { Badge(it, gauge.level) }
                }
                gauge.name?.let { Detail(it, large, lines = 1) }
                if (!large) {
                    Graph(
                        history, history.end, curves, 100f, says,
                        Modifier.fillMaxWidth().padding(top = 4.dp).height(40.dp),
                    )
                }
                gauge.detail?.let { Detail(it, large, Modifier.padding(top = if (large) 3.dp else 6.dp)) }
            }
        }
        if (large) LargeGraph(history, curves, 100f, says, 185.dp)
    }
}

@Composable
private fun Badge(text: String, level: HeatLevel) {
    val colors = LocalColors.current
    val (ground, ink) = if (level == HeatLevel.VeryHot) colors.dangerFill to colors.danger else colors.warnFill to colors.warn
    Box(Modifier.clip(CircleShape).background(ground).padding(horizontal = 9.dp, vertical = 3.dp)) {
        // Broken in two with large text, the number stays with its unit.
        Label(text.replace(" °C", "\u00a0°C"), figures(11.5f, 700), color = ink)
    }
}

/** Two texts at the two ends of a line, or below each other where they are too large for it. */
@Composable
private fun Ends(modifier: Modifier = Modifier, content: @Composable FlowRowScope.() -> Unit) =
    FlowRow(modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, content = content)

/** One of the lines of a card: what it is, its value now, and its colour. */
private class Entry(val text: String, val line: Line, val color: Color)

/** A card with a line for each of [entries]. */
@Composable
private fun LinesCard(
    title: String,
    entries: List<Entry>,
    history: StatsHistory,
    top: Float,
    says: String?,
    modifier: Modifier,
    large: Boolean,
    /** What the top of the graph stands for, where that is not plain. */
    scale: String? = null,
) {
    val curves = entries.map { Curve(it.line, it.color) }
    Card(modifier, large) {
        val sides = if (large) Modifier.padding(horizontal = LARGE_SIDES) else Modifier
        Column(sides) {
            Ends {
                Title(title, large, Modifier.alignByBaseline())
                scale?.let { Detail(it, large, Modifier.alignByBaseline()) }
            }
            FlowRow(
                Modifier.padding(top = if (large) 14.dp else 10.dp),
                horizontalArrangement = Arrangement.spacedBy(if (large) 20.dp else 24.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                entries.forEach {
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(7.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Dot(it.color)
                        Label(it.text, figures(if (large) 16f else 15f, 700), color = LocalColors.current.text)
                    }
                }
            }
        }
        if (large) {
            LargeGraph(history, curves, top, says, 165.dp)
        } else {
            Graph(
                history, history.end, curves, top, says,
                Modifier.fillMaxWidth().padding(top = 10.dp).height(46.dp),
            )
        }
    }
}

/** A part with a temperature now or in the last minute. */
internal class Heat(val title: String, val celsius: Int?, val line: Line)

internal fun heats(stats: PcStats, history: StatsHistory): List<Heat> = buildList {
    add(Heat("Processor", stats.cpuCelsius, history.processorHeat))
    val cards = cardsOf(stats)
    cards.forEachIndexed { index, card ->
        history.cards.getOrNull(index)?.let { add(Heat(graphicsTitle(index, cards.size), card.celsius, it.heat)) }
    }
}.filter { it.celsius != null || it.line.most != null }

/** The processor always has the same colour, whatever else there is. */
private fun TetherColors.ofHeat(heat: Heat, others: Int) =
    if (heat.title == "Processor") icon else listOf(accent, muted, ok)[others % 3]

@Composable
private fun TemperatureCard(heats: List<Heat>, history: StatsHistory, modifier: Modifier, large: Boolean) {
    val colors = LocalColors.current
    var others = 0
    val entries = heats.map { heat ->
        val color = colors.ofHeat(heat, others)
        if (color != colors.icon) others++
        // "Graphics 2 58 °C" would be two numbers in a row.
        val name = if (heat.title.last().isDigit()) "${heat.title}:" else heat.title
        Entry("$name ${heat.celsius?.let { "$it °C" } ?: "\u2014"}", heat.line, color)
    }
    val most = heats.mapNotNull { heat -> heat.line.most?.let { "${heat.title} ${it.roundToInt()} °C" } }
    LinesCard(
        "Temperature", entries, history, maxOf(100f, heats.maxOf { it.line.most ?: 0f }),
        atMost(most), modifier, large,
    )
}

private fun atMost(most: List<String>) =
    most.takeIf { it.isNotEmpty() }?.joinToString(", ", prefix = "Last minute, at most ")

@Composable
private fun NetworkCard(stats: PcStats, history: StatsHistory, modifier: Modifier, large: Boolean) {
    val colors = LocalColors.current
    val down = history.down.most
    val up = history.up.most
    val top = networkTop(maxOf(down ?: 0f, up ?: 0f))
    val least = networkTop(0f)
    fun now(arrow: String, value: Long?) = "$arrow ${value?.let(::speed) ?: "\u2014"}"
    LinesCard(
        "Network",
        listOfNotNull(
            Entry(now("\u2193", stats.netDown), history.down, colors.icon).takeIf { stats.netDown != null || down != null },
            Entry(now("\u2191", stats.netUp), history.up, colors.accent).takeIf { stats.netUp != null || up != null },
        ),
        history, top.toFloat(),
        atMost(
            listOfNotNull(
                down?.let { "${speed(it.roundToLong())} down" },
                up?.let { "${speed(it.roundToLong())} up" },
            ),
        ),
        modifier, large,
        // The least it goes to needs no words.
        scale = "up to ${top / least} MB/s".takeIf { top > least },
    )
}

@Composable
private fun DisksCard(disks: List<DiskRow>, modifier: Modifier, large: Boolean) {
    val colors = LocalColors.current
    val sides = if (large) Modifier.padding(start = LARGE_SIDES, end = LARGE_SIDES, bottom = 20.dp) else Modifier
    Card(modifier, large) {
        Column(if (large) sides.weight(1f) else sides, Arrangement.Center) {
            Title(if (disks.size > 1) "Disks" else "Disk", large)
            disks.forEach { disk ->
                Ends(Modifier.padding(top = if (large) 18.dp else 12.dp)) {
                    Label(disk.name, inter(if (large) 17f else 14f, 700), Modifier.alignByBaseline(), colors.text)
                    Detail(disk.space, large, Modifier.alignByBaseline())
                }
                Bar(disk.full ?: 0, if (large) 10.dp else 8.dp)
                disk.activity?.let { Detail(it, large, Modifier.padding(top = 7.dp)) }
            }
        }
    }
}

@Composable
private fun Bar(percent: Int, high: Dp) {
    val colors = LocalColors.current
    Box(
        Modifier
            .fillMaxWidth()
            .padding(top = 10.dp)
            .height(high)
            .clip(CircleShape)
            .background(colors.raise),
    ) {
        Box(Modifier.fillMaxWidth(percent / 100f).fillMaxHeight().clip(CircleShape).background(colors.accent))
    }
}
