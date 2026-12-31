package app.tether.phone.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import app.tether.phone.R
import app.tether.phone.link.DownloadsAre
import app.tether.phone.link.DownloadsCard
import app.tether.phone.link.DownloadsCardFeed
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.Tile
import app.tether.phone.ui.downloads.figures
import app.tether.phone.ui.downloads.speedText
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlinx.coroutines.flow.MutableStateFlow

/**
 * The PC's downloads in short, or `null` while nothing is known. As [rememberPcSong] it asks only while it is
 * on the screen, the app is in front and [on]: the PC is there, has downloads, and the box is on Home.
 */
@Composable
fun rememberDownloadsCard(on: Boolean, newFeed: () -> DownloadsCardFeed): DownloadsCard? {
    var feed by remember { mutableStateOf<DownloadsCardFeed?>(null) }
    LifecycleStartEffect(on) {
        feed = if (on) newFeed().also { it.start() } else null
        onStopOrDispose {
            feed?.stop()
            feed = null
        }
    }
    val none = remember { MutableStateFlow<DownloadsCard?>(null) }
    val ui by (feed?.ui ?: none).collectAsState()
    return ui
}

/** How the downloads stand, in a few words. */
internal fun cardText(card: DownloadsCard?): String = when (card?.are) {
    null -> "—"
    DownloadsAre.Listed -> when {
        card.downloading > 0 -> "${card.downloading} downloading"
        card.unpacking > 0 -> "${card.unpacking} unpacking"
        card.waiting > 0 -> "${card.waiting} waiting"
        else -> listOf(card.failed to "failed", card.paused to "paused", (card.finished ?: 0) to "finished")
            .filter { it.first > 0 }.fold("Nothing downloading") { all, (count, how) -> "$all · $count $how" }
    }
    DownloadsAre.Off -> "Off on the PC"
    DownloadsAre.NotRunning -> if (card.starting) "Starting…" else "Gopeed Custom is not running"
    DownloadsAre.NoGopeed -> "Gopeed Custom not found"
    DownloadsAre.NoAnswer -> "Gopeed Custom does not answer"
    DownloadsAre.DoorClosed -> "Gopeed Custom does not let Tether in"
    DownloadsAre.Unknown -> "Something went wrong"
}

/** Percent, only while something downloads that has a size. */
private fun percentOf(card: DownloadsCard?) =
    card?.takeIf { it.are == DownloadsAre.Listed && it.downloading > 0 }?.percent

/** "Downloads": how they go, and the page with all of them behind it. */
@Composable
internal fun DownloadsBox(card: DownloadsCard?, wide: Boolean, enabled: Boolean, modifier: Modifier, open: () -> Unit) {
    val colors = LocalColors.current
    val now = card.takeIf { enabled }
    val percent = percentOf(now)
    val speed = now?.takeIf { it.downloading > 0 }?.speed
    val large = LocalDensity.current.fontScale > 1.3f
    Tile(modifier, padding = PaddingValues(0.dp)) {
        Column(
            Modifier
                .clickable(enabled = enabled, role = Role.Button, onClickLabel = "Open", onClick = open)
                .fillMaxWidth()
                .then(if (wide) Modifier else Modifier.weight(1f))
                .heightIn(min = 60.dp)
                .testTag("downloads")
                .padding(14.dp),
            verticalArrangement = Arrangement.Center,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(if (wide) 12.dp else 10.dp)) {
                Glyph(R.drawable.ic_download, 24.dp)
                if (wide) {
                    Column(Modifier.weight(1f)) {
                        Label("Downloads", inter(14f, 650))
                        Label(
                            cardText(now) + if (percent != null) " · $percent% done" else "",
                            figures(12f, 450), Modifier.padding(top = 2.dp), colors.muted,
                        )
                        // Beside each other they would leave one word to a line.
                        if (large && speed != null) Label(speedText(speed), figures(14f, 700), Modifier.padding(top = 2.dp))
                    }
                    if (!large && speed != null) Label(speedText(speed), figures(14f, 700), lines = 1)
                    Glyph(R.drawable.ic_chevron, 20.dp, colors.muted)
                } else {
                    Column(Modifier.weight(1f)) {
                        TextUpTo {
                            Label("Downloads", inter(12.5f, 650), color = colors.muted, lines = 2)
                            Label(cardText(now), figures(if (percent != null) 13f else 12.5f, 650), Modifier.padding(top = 3.dp), lines = 3)
                            if (percent != null) Label("$percent%", figures(12f, 450), Modifier.padding(top = 2.dp), colors.muted)
                        }
                    }
                }
            }
            if (percent != null) ThinBar(percent / 100f, Modifier.padding(top = 10.dp))
        }
    }
}

/** How far it is. What it shows is said beside it in words, so a screen reader passes it over. */
@Composable
internal fun ThinBar(part: Float, modifier: Modifier = Modifier, color: Color = LocalColors.current.accent) {
    Box(modifier.fillMaxWidth().height(5.dp).clip(CircleShape).background(LocalColors.current.raise)) {
        Box(Modifier.fillMaxWidth(part.coerceIn(0f, 1f)).fillMaxHeight().clip(CircleShape).background(color))
    }
}
