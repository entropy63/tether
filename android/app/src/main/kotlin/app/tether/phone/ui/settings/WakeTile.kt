package app.tether.phone.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.tether.phone.link.HelperAnswer
import app.tether.phone.link.helperAddress
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Label
import app.tether.phone.ui.ThisDevice
import app.tether.phone.ui.Tile
import app.tether.phone.ui.TileTitle
import app.tether.phone.ui.clip.Field
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/** What came of asking the other computer after Save. The address is kept either way. */
sealed interface HelperSaid {
    data object Asking : HelperSaid
    data class Found(val pc: String) : HelperSaid
    /** It wakes [pc], and this phone is paired with [paired]. */
    data class OtherPc(val pc: String, val paired: String) : HelperSaid
    data object NotReached : HelperSaid
    data object Strange : HelperSaid
    /** Android's local network permission is missing, so it was not asked. */
    data object NotAllowed : HelperSaid
}

fun helperSaid(answer: HelperAnswer, paired: String): HelperSaid = when (answer) {
    is HelperAnswer.Wakes ->
        // Windows takes no notice of capitals in these names.
        if (answer.pc.equals(paired, ignoreCase = true)) HelperSaid.Found(answer.pc)
        else HelperSaid.OtherPc(answer.pc, paired)
    HelperAnswer.NotReached -> HelperSaid.NotReached
    HelperAnswer.Strange -> HelperSaid.Strange
}

private fun words(said: HelperSaid): String = when (said) {
    HelperSaid.Asking -> "Asking…"
    is HelperSaid.Found -> "Found. It wakes ${said.pc}."
    is HelperSaid.OtherPc -> "Saved, but it wakes ${said.pc}. This ${ThisDevice.word} is paired with ${said.paired}."
    HelperSaid.NotReached -> "Saved, but not reached. Turn Tailscale on, here and on that computer."
    HelperSaid.Strange -> "Saved, but what answered there is not Tether Wake. Check the address."
    HelperSaid.NotAllowed -> "Saved. To reach it, allow local network access at the top of this page."
}

/**
 * The other computer that wakes the PC while the phone is away. [kept] is its address,
 * which [save] replaces (empty removes it); [said] is what came of the last Save.
 */
@Composable
fun WakeTile(kept: String, said: HelperSaid?, save: (String) -> Unit) {
    val colors = LocalColors.current
    var text by rememberSaveable(kept) { mutableStateOf(kept) }
    var wrong by rememberSaveable { mutableStateOf(false) }
    val changed = text.trim() != kept
    val failed = said is HelperSaid.NotReached || said is HelperSaid.Strange || said is HelperSaid.NotAllowed
    Tile(Modifier.fillMaxWidth()) {
        TileTitle("Wake through another computer")
        Label(
            "At home, Tether wakes your PC itself. Away from home, a computer there that is always on can do it, " +
                "with Tether Wake and Tailscale on it.",
            inter(13f, 500, 1.4f),
        )
        Row(
            Modifier.padding(top = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Field(
                text, { text = it; wrong = false }, "Address Tether Wake shows",
                Modifier.weight(1f), fill = colors.raise,
            )
            Button({
                val address = helperAddress(text)
                if (address != null || text.isBlank()) {
                    wrong = false
                    text = address?.text().orEmpty()
                    save(text)
                } else {
                    wrong = true
                }
            }, kind = ButtonKind.Primary, enabled = changed || failed) {
                Label(if (failed && !changed) "Check" else "Save", inter(13f, 700))
            }
        }
        val note = when {
            wrong -> "Enter the address as Tether Wake shows it (http://100. and so on), or that computer's Tailscale name."
            changed || said == null -> null
            else -> words(said)
        }
        if (note != null) {
            val quiet = !wrong && (said is HelperSaid.Found || said is HelperSaid.Asking)
            Label(
                note, inter(12.5f, 550, 1.4f),
                Modifier.padding(top = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
                if (quiet) colors.muted else colors.warn,
            )
        }
    }
}
