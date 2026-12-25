package app.tether.phone.ui.stats

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.link.PcStats
import app.tether.phone.ui.BottomFade
import app.tether.phone.ui.Button
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.LocalBottomCover
import app.tether.phone.ui.Tile
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import java.text.DateFormat
import java.util.Date

/** "Stats": one reading of the PC, and a button for another. */
@Composable
fun StatsScreen(
    ui: StatsUi,
    /** The PC can be asked now. */
    online: Boolean,
    /** It is there, but its Tether is too old for this. */
    needsUpdate: Boolean,
    readAgain: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LocalColors.current
    Box(modifier.fillMaxSize()) {
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(start = 14.dp, end = 14.dp, top = 6.dp, bottom = 20.dp + LocalBottomCover.current),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(
                Modifier.padding(start = 4.dp, end = 4.dp, top = 8.dp, bottom = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Label("Stats", inter(22f, 750), Modifier.weight(1f), lines = 1)
                ui.readAt?.let { at ->
                    val time = DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(at))
                    Box(
                        Modifier
                            .clip(RoundedCornerShape(50))
                            .background(colors.card)
                            .padding(horizontal = 12.dp, vertical = 7.dp),
                    ) { Label("Read at $time", inter(12.5f, 650), color = colors.muted) }
                }
            }
            if (needsUpdate) {
                Tile(Modifier.fillMaxWidth()) {
                    Label("Update Tether on the PC to see its stats here.", inter(14f, 550, 1.4f))
                }
                return@Column
            }
            ui.stats?.let { Reading(it) }
            val word = when {
                ui.reading -> "Reading\u2026"
                !online -> "The PC cannot be reached."
                ui.failed -> "Could not read the PC."
                else -> null
            }
            if (word != null) {
                Label(word, inter(13f, 550), Modifier.fillMaxWidth(), colors.muted, TextAlign.Center)
            }
            Button(
                readAgain,
                Modifier.fillMaxWidth().height(56.dp),
                enabled = online && !ui.reading,
                radius = 16.dp,
            ) {
                Glyph(R.drawable.ic_restart, 20.dp)
                Label("Read again", inter(15f, 800))
            }
            Label(
                "Stats are read only while this screen is open.", inter(12f, 450), Modifier.fillMaxWidth(),
                colors.muted, TextAlign.Center,
            )
        }
        BottomFade()
    }
}

@Composable
private fun Card(content: @Composable () -> Unit) {
    val colors = LocalColors.current
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(colors.card).padding(14.dp)) {
        content()
    }
}

@Composable
private fun Title(text: String, modifier: Modifier = Modifier) {
    Label(text, inter(13f, 650), modifier, LocalColors.current.muted)
}

@Composable
private fun Reading(stats: PcStats) {
    val colors = LocalColors.current
    gauges(stats).forEach { gauge ->
        Card {
            Row {
                Title(gauge.title, Modifier.weight(1f).alignByBaseline())
                gauge.percent?.let { Label("$it%", inter(22f, 750), Modifier.alignByBaseline()) }
            }
            gauge.percent?.let { percent ->
                Box(
                    Modifier
                        .fillMaxWidth()
                        .padding(top = 10.dp)
                        .height(8.dp)
                        .clip(RoundedCornerShape(9.dp))
                        .background(colors.raise),
                ) {
                    Box(
                        Modifier
                            .fillMaxWidth(percent / 100f)
                            .fillMaxHeight()
                            .clip(RoundedCornerShape(9.dp))
                            .background(colors.accent),
                    )
                }
            }
            gauge.detail?.let { Label(it, inter(12f, 450), Modifier.padding(top = 7.dp), colors.muted) }
        }
    }
    val down = stats.netDown?.let { "\u2193 ${speed(it)}" }
    val up = stats.netUp?.let { "\u2191 ${speed(it)}" }
    val running = stats.uptimeSecs?.let { "Uptime ${uptime(it)}" }
    val network = down != null || up != null
    if (network || running != null) {
        Card {
            Title(if (network) "Network" else "Uptime", Modifier.padding(bottom = 10.dp))
            if (network) {
                Row(horizontalArrangement = Arrangement.spacedBy(24.dp)) {
                    listOfNotNull(down, up).forEach { Label(it, inter(15f, 700)) }
                }
            }
            running?.let {
                Label(it, inter(12f, 450), Modifier.padding(top = if (network) 7.dp else 0.dp), colors.muted)
            }
        }
    }
}
