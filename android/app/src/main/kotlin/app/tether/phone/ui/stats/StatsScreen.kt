package app.tether.phone.ui.stats

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.tether.phone.link.PcStats
import app.tether.phone.ui.BottomFade
import app.tether.phone.ui.Dot
import app.tether.phone.ui.HEADER_HIGH
import app.tether.phone.ui.HEADER_TOP
import app.tether.phone.ui.HEADER_UNDER_TEXT
import app.tether.phone.ui.Label
import app.tether.phone.ui.LocalBottomCover
import app.tether.phone.ui.PAGE_TITLE
import app.tether.phone.ui.PageHeader
import app.tether.phone.ui.Tile
import app.tether.phone.ui.headerChip
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import java.text.DateFormat
import java.util.Date

private val SIDES = 14.dp
private val TOP = 6.dp
private val GAP = 10.dp

/** Below the last line. */
private val LAST = 16.dp

/** From these widths on there are three cards beside each other, or two. */
private val THREE = 960.dp
private val TWO = 600.dp

/** The least height of a large card. */
private val LARGE = 230.dp

/** "Stats": the PC, live while this is on the screen. */
@Composable
fun StatsScreen(
    ui: StatsUi,
    /** The PC can be asked now. */
    online: Boolean,
    /** It is there, but its Tether is too old for this. */
    needsUpdate: Boolean,
    modifier: Modifier = Modifier,
) {
    val colors = LocalColors.current
    BoxWithConstraints(modifier.fillMaxSize()) {
        val (wide, high) = maxWidth to maxHeight
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(start = SIDES, end = SIDES, top = TOP, bottom = LAST + LocalBottomCover.current),
            verticalArrangement = Arrangement.spacedBy(GAP),
        ) {
            PageHeader(under = HEADER_UNDER_TEXT, spaced = GAP) {
                Label("Stats", PAGE_TITLE, Modifier.weight(1f), lines = 1)
                ui.readAt?.let { at ->
                    val time = DateFormat.getTimeInstance(DateFormat.MEDIUM).format(Date(at))
                    Row(
                        Modifier.headerChip(colors.card),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Dot(if (ui.fresh) colors.ok else colors.warn)
                        Label(if (ui.fresh) "Live" else "Old, from $time", inter(12.5f, 650), color = colors.muted)
                    }
                }
            }
            if (needsUpdate) {
                Tile(Modifier.fillMaxWidth()) {
                    Label("Update Tether on the PC to see its stats here.", inter(14f, 550, 1.4f))
                }
                return@Column
            }
            val word = when {
                !online -> "The PC cannot be reached."
                ui.failed && !ui.fresh -> "Could not read the PC."
                ui.stats == null -> "Reading\u2026"
                else -> null
            }
            // Above the numbers: it says why they are old.
            if (word != null) {
                Label(word, inter(13f, 550), Modifier.fillMaxWidth(), colors.muted, TextAlign.Center)
            }
            ui.stats?.let { stats ->
                val columns = columns(wide)
                // On a phone the temperatures are only in the cards of their parts.
                val cards = cards(stats, ui.history, temperature = columns > 1)
                Cards(cards, columns, high, said = word != null, Modifier.alpha(if (ui.fresh) 1f else 0.55f))
            }
            Foot(ui.stats)
        }
        BottomFade()
    }
}

/** By the room of the page itself, which on a tablet may be half of the screen. */
@Composable
private fun columns(wide: Dp): Int {
    val text = LocalDensity.current.fontScale.coerceAtLeast(1f)
    return when {
        wide >= THREE * text -> 3
        wide >= TWO * text -> 2
        else -> 1
    }
}

/** So many cards to each row, the fuller rows first. The cards of a row share its whole width. */
internal fun rows(cards: Int, columns: Int): List<Int> {
    if (cards == 0) return emptyList()
    val rows = (cards + columns - 1) / columns
    return List(rows) { cards / rows + if (it < cards % rows) 1 else 0 }
}

@Composable
private fun Cards(
    cards: List<StatsCard>,
    columns: Int,
    /** The height of the page. */
    high: Dp,
    /** There is a line above them. */
    said: Boolean,
    modifier: Modifier,
) {
    Column(modifier, verticalArrangement = Arrangement.spacedBy(GAP)) {
        if (columns == 1) {
            cards.forEach { it(Modifier.fillMaxWidth(), false) }
            return@Column
        }
        val rows = rows(cards.size, columns)
        // What the title, the line at the end and the bar leave: then nothing has to scroll.
        val line = with(LocalDensity.current) { 16.sp.toDp() }
        val taken = TOP + HEADER_TOP + HEADER_HIGH + HEADER_UNDER_TEXT + GAP + line + LAST +
            LocalBottomCover.current + (if (said) line + GAP else 0.dp) + GAP * (rows.size - 1)
        val room = (high - taken) / rows.size.coerceAtLeast(1)
        val large = columns == 3 || room >= LARGE
        val least: Dp = if (large) maxOf(room, LARGE) else 0.dp
        var next = 0
        rows.forEach { count ->
            Row(
                Modifier.fillMaxWidth().heightIn(min = least).height(IntrinsicSize.Min),
                horizontalArrangement = Arrangement.spacedBy(GAP),
            ) {
                repeat(count) { cards[next++](Modifier.weight(1f).fillMaxHeight(), large) }
            }
        }
    }
}

@Composable
private fun Foot(stats: PcStats?) {
    val colors = LocalColors.current
    FlowRow(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(14.dp, Alignment.CenterHorizontally),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Label(
            "The last minute. Live only while this screen is open.", inter(12f, 450),
            color = colors.muted, align = TextAlign.Center,
        )
        stats?.uptimeSecs?.let { Label("Uptime ${uptime(it)}", inter(12f, 450), color = colors.muted) }
    }
}
