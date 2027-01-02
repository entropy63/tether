package app.tether.phone.ui.screen

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.screen.ListedSize
import app.tether.phone.screen.PcSize
import app.tether.phone.screen.PcSizes
import app.tether.phone.screen.ShapeNow
import app.tether.phone.ui.Button
import app.tether.phone.ui.Choice
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.ThisDevice
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/** Why the PC's screen has its own size although another was chosen. */
enum class WhySize(val words: String) {
    Busy("Something is in full screen on the PC, so its size stays."),
    Borrowed("Another program has changed the PC's screen, so its size stays as it is."),
    Failed("Windows did not take that size, so nothing was changed."),
    Duplicated("The PC's screens show the same picture, so their size stays as it is."),
    Turned("The PC's screen is turned, so its size stays as it is."),
    Waiting("The PC is still putting its screen back. Try again in a moment."),
    Overtaken("Another device has just chosen a size."),
    Changed("The PC's screen was put back or changed at the PC."),
}

/** What it means that the PC says [now] of the size, after it said [was]; `null`: all is well. */
fun whySize(was: ShapeNow?, now: ShapeNow?): WhySize? = when (now) {
    ShapeNow.Matched, ShapeNow.Trial -> null
    ShapeNow.Busy -> WhySize.Busy
    ShapeNow.Borrowed -> WhySize.Borrowed
    ShapeNow.Failed -> WhySize.Failed
    ShapeNow.Duplicated -> WhySize.Duplicated
    ShapeNow.Turned -> WhySize.Turned
    ShapeNow.Waiting -> WhySize.Waiting
    ShapeNow.Overtaken -> WhySize.Overtaken
    null -> if (was == null) WhySize.Failed else WhySize.Changed
}

/**
 * The PC's own resolution while the preview is open. [can] is the PC's word: `null` when it
 * cannot, `false` while its switch is off. [now]: the size of the screen in the picture.
 * [chosen]: the size asked for here, `null` for as in Windows. [sizes]: what there is to choose
 * from, `null` while the PC is asked. [matched]: Match phone has the say.
 */
data class PcSizeUi(
    val can: Boolean? = null,
    val now: PcSize? = null,
    val chosen: PcSize? = null,
    val sizes: PcSizes? = null,
    val matched: Boolean = false,
    val why: WhySize? = null,
) {
    /** When the size of the phone's choice goes back, and with it what is chosen for it. */
    val goesBack get() = when {
        matched -> "It goes back when you leave full screen."
        chosen != null && why == null -> "It goes back when the preview closes."
        else -> null
    }
}

/** In the preview's settings; nothing where the PC cannot. */
@Composable
internal fun PcResolution(ui: PcSizeUi, choose: (PcSize?) -> Unit, ask: () -> Unit = {}) {
    if (ui.can == null) return
    val colors = LocalColors.current
    val quiet = ui.matched || !ui.can
    var opened by remember { mutableStateOf(false) }
    val open = opened && !quiet
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Fold(if (ui.matched) "Match ${ThisDevice.word} sets it" else ui.now?.words ?: "As in Windows", open, !quiet) { opened = !open }
        if (open) Sizes(ui, choose, ask)
        val why = ui.why?.takeIf { !quiet }
        if (why != null) {
            Label(
                why.words, inter(13f, 550, 1.4f),
                Modifier.padding(top = 2.dp).semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
        if (!ui.matched) {
            Label(
                if (ui.can) "Your PC goes back to its own size when the preview closes."
                else SWITCH_FIRST,
                inter(12f, 450, 1.4f), Modifier.padding(top = 2.dp), colors.muted,
            )
        }
    }
}

/** A row that opens what is under it. */
@Composable
private fun Fold(text: String, open: Boolean, enabled: Boolean, onClick: () -> Unit) {
    val colors = LocalColors.current
    val ink = if (enabled) colors.text else colors.muted
    Row(
        Modifier
            .fillMaxWidth()
            .defaultMinSize(minHeight = 48.dp)
            .clip(RoundedCornerShape(11.dp))
            .background(colors.raise)
            .clickable(enabled, role = Role.Button, onClick = onClick)
            .semantics { if (enabled) stateDescription = if (open) "Open" else "Closed" }
            .padding(horizontal = 14.dp, vertical = 8.dp),
        Arrangement.spacedBy(8.dp),
        Alignment.CenterVertically,
    ) {
        TextUpTo { Label(text, inter(13.5f, 700), Modifier.weight(1f), ink, lines = 1) }
        if (enabled) Box(Modifier.rotate(if (open) 180f else 0f)) { Glyph(R.drawable.ic_down, 18.dp, ink) }
    }
}

@Composable
private fun Sizes(ui: PcSizeUi, choose: (PcSize?) -> Unit, ask: () -> Unit) {
    val colors = LocalColors.current
    val chosen = ui.chosen.takeIf { ui.why == null }
    val all = ui.sizes?.list.orEmpty()
    val saved = all.firstOrNull { it.saved }
    val own = all.firstOrNull { it.own } ?: saved
    // The one that is saved needs no second place.
    val (alike, others) = all.filter { !it.saved }.partition { own == null || it.size.isLike(own.size) }
    val windows = listOfNotNull("As in Windows", saved?.size?.words).joinToString(", ")
    Choice(chosen == null, { choose(null) }, Modifier.fillMaxWidth()) {
        TextUpTo { Label(windows, inter(13f, 700), lines = 1) }
    }
    when {
        ui.sizes == null -> Label("Asking the PC…", inter(12f, 450, 1.4f), color = colors.muted)
        ui.sizes.why != null && ui.why == null -> {
            val words = if (ui.sizes.why == ShapeNow.Failed) "The PC did not say which sizes it has."
            else whySize(null, ui.sizes.why)?.words
            if (words != null) Label(words, inter(13f, 550, 1.4f))
            if (ui.sizes.why == ShapeNow.Failed) Button(ask) { Label("Try again", inter(13f, 700)) }
        }
    }
    Grid(alike, chosen, choose)
    if (others.isNotEmpty()) {
        var more by remember { mutableStateOf(others.any { it.size == chosen }) }
        Fold("Other sizes", more, enabled = true) { more = !more }
        if (more) Grid(others, chosen, choose)
    }
}

@Composable
private fun Grid(sizes: List<ListedSize>, chosen: PcSize?, choose: (PcSize?) -> Unit) {
    sizes.chunked(2).forEach { row ->
        Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), Arrangement.spacedBy(6.dp)) {
            row.forEach { each ->
                Choice(each.size == chosen, { choose(each.size) }, Modifier.weight(1f).fillMaxHeight()) {
                    TextUpTo {
                        Column(horizontalAlignment = Alignment.CenterHorizontally) {
                            Label(each.size.words, inter(13f, 700), lines = 1)
                            if (each.own) Label("The monitor's own", inter(11.5f, 500), lines = 1)
                        }
                    }
                }
            }
            if (row.size == 1) Spacer(Modifier.weight(1f))
        }
    }
}
