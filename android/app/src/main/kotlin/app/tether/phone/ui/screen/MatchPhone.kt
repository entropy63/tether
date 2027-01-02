package app.tether.phone.ui.screen

import android.content.Context
import android.view.WindowManager
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.tether.phone.screen.PhoneShape
import app.tether.phone.screen.ShapeNow
import app.tether.phone.ui.Choice
import app.tether.phone.ui.Label
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.ThisDevice
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlinx.coroutines.delay

/** Why the picture is Fit although Match phone was chosen. */
enum class WhyFit(private val said: String) {
    Busy("Something is in full screen on the PC, so its monitor stays as it is."),
    Borrowed("Another program has changed the PC's screen, so it stays as it is."),
    Failed("The PC's monitor could not take the %s's shape."),
    Duplicated("The PC's screens show the same picture, so they stay as they are."),
    Turned("The PC's screen is turned, so it stays as it is."),
    NotKept("Nobody kept it, so the PC's monitor is back as it was."),
    Changed("The PC's monitor was put back or changed at the PC.");

    val words get() = said.format(ThisDevice.word)
}

/**
 * What it means that the PC says [now], after it said [was]; `null`: all is well. [timeUp]: a
 * trial that nobody answers is over by now.
 */
fun whyFit(was: ShapeNow?, now: ShapeNow?, timeUp: Boolean = true): WhyFit? = when (now) {
    ShapeNow.Matched, ShapeNow.Trial -> null
    ShapeNow.Busy -> WhyFit.Busy
    ShapeNow.Borrowed -> WhyFit.Borrowed
    // The PC says the last two only to a phone that asks for a size.
    ShapeNow.Failed, ShapeNow.Waiting, ShapeNow.Overtaken -> WhyFit.Failed
    ShapeNow.Duplicated -> WhyFit.Duplicated
    ShapeNow.Turned -> WhyFit.Turned
    null -> when (was) {
        ShapeNow.Trial -> if (timeUp) WhyFit.NotKept else WhyFit.Changed
        ShapeNow.Matched -> WhyFit.Changed
        else -> WhyFit.Failed
    }
}

/**
 * The choice between Fit and Match phone. [can] is the PC's word: `null` when none of its
 * monitors can, `false` while its switch is off. [on]: it is so now. [trial]: the seconds
 * left to keep it.
 */
data class MatchUi(
    val can: Boolean? = null,
    val on: Boolean = false,
    val trial: Int? = null,
    val why: WhyFit? = null,
)

/** The switch at the PC is off, for this and for the PC's resolution. */
internal const val SWITCH_FIRST =
    "Turn on “Let phones change the screen's size while they watch” in Tether on the PC first."

/** As long as the PC waits for an answer (tether-control keeper.rs), if it does not say. */
internal const val TRIAL_SECONDS = 15

/** The trial is over at the PC while the phone still counts one of these, or none. */
internal const val LAST_SECONDS = 2

/** All of the phone, also what is beside a camera or behind the system's bars. */
internal fun phoneShape(context: Context): PhoneShape {
    val screen = context.getSystemService(WindowManager::class.java).maximumWindowMetrics.bounds
    return PhoneShape(maxOf(screen.width(), screen.height()), minOf(screen.width(), screen.height()))
}

/** In the menu of the full screen; nothing where the PC cannot. */
@Composable
internal fun PictureChoice(match: MatchUi, choose: (Boolean) -> Unit) {
    if (match.can == null) return
    val colors = LocalColors.current
    Label("Picture", inter(12.5f, 650), color = colors.muted)
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp)) {
        Choice(!match.on, { choose(false) }, Modifier.weight(1f)) { Label("Fit", inter(13f, 700), lines = 1) }
        Choice(
            match.on, { choose(true) }, Modifier.weight(1f), enabled = match.can,
            contentColor = if (match.can) colors.text else colors.muted,
        ) { Label("Match ${ThisDevice.word}", inter(13f, 700), lines = 1) }
    }
    Label(
        when {
            !match.can -> SWITCH_FIRST
            match.why != null -> match.why.words
            else -> "The PC's monitor takes the ${ThisDevice.word}'s shape while this is open."
        },
        inter(12f, 450, 1.4f), color = colors.muted,
    )
}

/** The first time on a monitor: whether it stays so. */
@Composable
internal fun TrialCard(seconds: Int, keep: (Boolean) -> Unit, modifier: Modifier = Modifier) {
    val colors = LocalColors.current
    TextUpTo {
        Row(
            modifier
                .widthIn(max = 560.dp)
                .clip(RoundedCornerShape(18.dp))
                .background(colors.window)
                // Nothing under it is touched through it.
                .pointerInput(Unit) {}
                .padding(start = 18.dp, top = 10.dp, end = 10.dp, bottom = 10.dp),
            Arrangement.spacedBy(8.dp),
            Alignment.CenterVertically,
        ) {
            Box(Modifier.weight(1f, fill = false).padding(end = 10.dp)) {
                Column {
                    Label("Does the monitor look right?", inter(14f, 700))
                    Label("It goes back by itself in $seconds s.", inter(12f, 450, 1.4f), color = colors.muted)
                }
            }
            Answer("Back", colors.raise, colors.text) { keep(false) }
            Answer("Keep", colors.accent, colors.onAccent) { keep(true) }
        }
    }
}

@Composable
private fun Answer(text: String, fill: Color, ink: Color, onClick: () -> Unit) {
    Box(
        Modifier
            .defaultMinSize(minWidth = 76.dp, minHeight = 48.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(fill)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 16.dp),
        Alignment.Center,
    ) { Label(text, inter(14f, 700), color = ink, lines = 1) }
}

private const val SAID_FOR_MS = 6_000L

/** Why the PC's screen stays as it is, over the picture for a moment. It stays to be read in the menu or settings. */
@Composable
internal fun WhyNote(why: String?, modifier: Modifier = Modifier) {
    var shown by remember(why) { mutableStateOf(why != null) }
    LaunchedEffect(why) {
        delay(SAID_FOR_MS)
        shown = false
    }
    if (why == null || !shown) return
    Box(
        modifier
            .widthIn(max = 560.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(SHADE)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(horizontal = 16.dp, vertical = 12.dp),
    ) {
        TextUpTo { Label(why, inter(13.5f, 550, 1.4f), color = Color.White, align = TextAlign.Center) }
    }
}
