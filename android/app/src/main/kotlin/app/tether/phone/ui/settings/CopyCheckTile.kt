package app.tether.phone.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.tether.phone.clip.CopyCheck
import app.tether.phone.clip.LogAnswer
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Label
import app.tether.phone.ui.ThisDevice
import app.tether.phone.ui.Tile
import app.tether.phone.ui.TileTitle
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter

/**
 * Every link between a copy made in another app and the PC, so that a break can be
 * seen on the phone itself. Only yes, no and times of day: nothing that was copied.
 */
@Composable
fun CopyCheckTile(
    check: CopyCheck,
    run: () -> Unit,
    others: () -> Unit,
    modifier: Modifier = Modifier,
    /** Opens Android's Accessibility page. */
    noticer: () -> Unit = {},
) {
    val colors = LocalColors.current
    val log = check.log
    // Trying the other ways takes a few minutes, and only works with Tether in front.
    if (log.trial != null) {
        val view = LocalView.current
        DisposableEffect(view) {
            view.keepScreenOn = true
            onDispose { view.keepScreenOn = false }
        }
    }
    Tile(modifier.fillMaxWidth()) {
        TileTitle("Copy check")
        if (check.noticing) {
            Line("Noticing by Accessibility", "On")
            Line("Small window opened", clockTime(check.lastWindow))
            Line("Last copy sent to the PC", clockTime(check.lastSent))
            Label(verdict(check), inter(13f, 600, 1.4f), Modifier.padding(top = 10.dp))
        } else {
            Line("Permission to read logs", yesNo(check.permission))
            Line("Group for reading logs", check.logGroup?.let(::yesNo) ?: "Unknown")
            Line("Appear on top", yesNo(check.overlay))
            Line("In front when asked", log.askedInFront?.let(::yesNo) ?: "Not asked yet")
            Line("A system box came up", log.windowSeen?.let(::yesNo) ?: "Not asked yet")
            Line(
                "Android's answer",
                when {
                    log.checking -> "Waiting"
                    log.answer == null -> "Not asked yet"
                    log.answer.kind == LogAnswer.Kind.YES -> "Yes, after ${log.answer.seconds} s"
                    log.answer.kind == LogAnswer.Kind.NO -> "No, after ${log.answer.seconds} s"
                    else -> "None after ${log.answer.seconds} s"
                },
            )
            Line("Log reader", if (log.readerRunning) "Running" else "Not running")
            Line("Last clipboard line", clockTime(log.lastLine))
            Line("Small window opened", clockTime(check.lastWindow))
            Line("Last copy sent to the PC", clockTime(check.lastSent))
            Label(verdict(check), inter(13f, 600, 1.4f), Modifier.padding(top = 10.dp))
            log.trialResult?.let { Label(it, inter(12.5f, 450), Modifier.padding(top = 4.dp), colors.muted) }
            Row(Modifier.padding(top = 10.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(run, kind = ButtonKind.Primary, enabled = check.permission) { Label("Check now", inter(13f, 700)) }
                Button(others, enabled = check.permission && log.refused && log.trial == null) {
                    Label("Try other ways", inter(13f, 700))
                }
            }
            // Always to be found here, also while the log route happens to be working.
            Label(
                "No log box at all: turn on “Tether: notice copies” under Accessibility.",
                inter(12.5f, 450, 1.4f), Modifier.padding(top = 12.dp), colors.muted,
            )
            Button(noticer, Modifier.padding(top = 8.dp)) { Label("Open Accessibility", inter(13f, 700)) }
        }
    }
}

@Composable
private fun Line(name: String, value: String) {
    Row(Modifier.fillMaxWidth().padding(vertical = 3.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Label(name, inter(13f, 450), Modifier.weight(1f), LocalColors.current.muted)
        Label(value, inter(13f, 600), align = TextAlign.End)
    }
}

private fun yesNo(yes: Boolean) = if (yes) "Yes" else "No"

private val TIME = DateTimeFormatter.ofPattern("HH:mm:ss")

private fun clockTime(at: Long?): String =
    at?.let { TIME.format(Instant.ofEpochMilli(it).atZone(ZoneId.systemDefault())) } ?: "Not yet"

/** One sentence: working or not, and what to do next. */
internal fun verdict(check: CopyCheck): String {
    val log = check.log
    val trial = log.trial
    return when {
        check.noticing && check.lastWindowSent != null -> "Working: a copy made in another app reached the PC."
        check.noticing -> "On. Now copy something in another app, then look here again."
        !check.permission -> "Not working: the permission is missing. Give it from the PC (see Sync setup)."
        check.logGroup == false -> "Not working: restart the ${ThisDevice.word}, so that the permission takes hold."
        trial != null && trial.waitSeconds > 0 ->
            "Trying ${trial.command.label} in ${trial.waitSeconds} s. Keep Tether open."
        log.checking && log.quiet ->
            "No box has come up. If none does, restart the ${ThisDevice.word} and press Check now."
        log.checking -> "Checking. If Android asks, choose “Allow one-time access”."
        log.flowing && !check.overlay -> "Not working yet: allow “Appear on top”."
        log.flowing && check.lastWindowSent != null -> "Working: a copy made in another app reached the PC."
        log.flowing && log.lastLine != null -> "Android reports copies to Tether. None has reached the PC yet."
        log.flowing -> "Log access is on. Now copy something in another app, then look here again."
        log.refused && log.answer?.kind == LogAnswer.Kind.NONE ->
            "Not working: Android has not answered. Restart the ${ThisDevice.word}, then check again."
        log.refused && log.tooSoon -> "Not working: Android repeats its last no for a minute. Wait, then check again."
        log.refused && log.windowSeen == true ->
            "Not working. Wait a minute, check again and choose “Allow one-time access”."
        log.refused -> "Not working: Android said no without asking. Press Try other ways."
        log.readerError != null -> "Not working: the log reader stopped (${log.readerError}). Press Check now."
        else -> "Not checked yet. Press Check now."
    }
}
