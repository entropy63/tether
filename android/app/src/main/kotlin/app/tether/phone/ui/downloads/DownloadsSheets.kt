package app.tether.phone.ui.downloads

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicSecureTextField
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.link.After
import app.tether.phone.link.AfterAction
import app.tether.phone.link.AskedPassword
import app.tether.phone.link.Download
import app.tether.phone.link.DownloadAsk
import app.tether.phone.link.DownloadState
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.ConfirmContent
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.Sheet
import app.tether.phone.ui.home.ThinBar
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/** What asks first. */
private enum class Sure { Delete, Cancel }

/** What can be done with one download. */
@Composable
internal fun RowSheet(
    row: Download, busy: Boolean, why: String?, asked: AskedPassword?, pc: String,
    act: (Download, DownloadAsk) -> Unit, close: () -> Unit,
    /** Nothing can be done until the PC answers again: what is the matter. */
    waiting: String? = null,
    /** An unfinished one can leave the list without its file. */
    canKeep: Boolean = false,
) {
    var sure by remember { mutableStateOf<Sure?>(null) }
    // It stands with the others from here on.
    if (row.unpacking) LaunchedEffect(Unit) { close() }
    Sheet(onDismiss = close) {
        when (sure.takeIf { waiting == null }) {
            Sure.Delete -> ConfirmContent(
                R.drawable.ic_trash, "Delete the file too?",
                if (row.state == DownloadState.Finished) {
                    "${nameOf(row)} (${bytesText(row.size ?: row.done)}) goes to the Recycle Bin on $pc and leaves the list."
                } else {
                    "What has arrived of ${nameOf(row)} (${bytesText(row.done)}) goes to the Recycle Bin on $pc, and it leaves the list."
                },
                "Delete file", onCancel = { sure = null },
                onConfirm = {
                    // It may have finished while the question stood here.
                    act(row, if (row.state == DownloadState.Finished) DownloadAsk.removeFile(row.id) else DownloadAsk.cancel(row.id))
                    close()
                },
            )
            Sure.Cancel -> ConfirmContent(
                R.drawable.ic_trash, "Cancel download?", "What has arrived goes to the Recycle Bin on $pc.",
                "Cancel download", onCancel = { sure = null },
                onConfirm = {
                    act(row, DownloadAsk.cancel(row.id))
                    close()
                },
                cancel = "Back",
            )
            null -> RowContent(row, busy, why, waiting, canKeep, asked?.takeIf { it.id == row.id }, pc, act, close) { sure = it }
        }
    }
}

@Composable
private fun ColumnScope.RowContent(
    row: Download, busy: Boolean, why: String?, waiting: String?, canKeep: Boolean, asked: AskedPassword?, pc: String,
    act: (Download, DownloadAsk) -> Unit, close: () -> Unit, ask: (Sure) -> Unit,
) {
    val colors = LocalColors.current
    Name(row, size = 18f, whole = true)
    val (word, rest) = if (row.active) rowText(row) else "Finished" to doneText(row.copy(canUnpack = false))
    val about = listOf(word, rest).filter { it.isNotEmpty() }.joinToString(" · ")
    Label(
        if (LocalDensity.current.fontScale > 1.3f) unbroken(about) else about, figures(13f, 450), Modifier.padding(top = 4.dp), colors.muted,
    )
    if (row.state == DownloadState.Failed) Label(whyText(row.why, pc), inter(13f, 550), Modifier.padding(top = 4.dp), colors.danger)
    if (row.active) row.part?.let { ThinBar(it, Modifier.padding(top = 12.dp)) }
    if (waiting != null) Label(waiting, inter(13f, 550), Modifier.padding(top = 10.dp), colors.muted)
    if (why != null && asked == null) Problem(whyText(why, pc))
    Column(Modifier.padding(top = 12.dp)) {
        when (row.state) {
            DownloadState.Finished -> {
                if (row.uploading) {
                    Act(R.drawable.ic_pause, "Pause", "Stops uploading to others.", busy) { act(row, DownloadAsk.pause(row.id)) }
                }
                if (asked != null) {
                    Password(row, asked, busy, act)
                } else if (row.canUnpack) {
                    val kind = kindOf(row.name)
                    Act(R.drawable.ic_unpack, "Unpack", "The $kind stays.", busy) { act(row, DownloadAsk.unpack(row.id, delete = false)) }
                    Act(R.drawable.ic_unpack, "Unpack and delete", "Deletes the $kind once it is unpacked.", busy) {
                        act(row, DownloadAsk.unpack(row.id, delete = true))
                    }
                }
                Act(R.drawable.ic_list_remove, "Remove from the list", "The file stays on $pc.", busy) {
                    act(row, DownloadAsk.remove(row.id))
                    close()
                }
                Act(R.drawable.ic_trash, "Delete the file too", null, busy, danger = true, last = true) { ask(Sure.Delete) }
            }
            // Something newer than this app: it does not know what may be done with it.
            DownloadState.Unknown -> {}
            else -> {
                val (icon, name, does) = when (row.state) {
                    DownloadState.Paused -> Triple(R.drawable.ic_play, "Resume", DownloadAsk.goOn(row.id))
                    DownloadState.Failed -> Triple(R.drawable.ic_restart, "Try again", DownloadAsk.tryAgain(row.id))
                    else -> Triple(R.drawable.ic_pause, "Pause", DownloadAsk.pause(row.id))
                }
                Button(
                    { act(row, does) }, Modifier.fillMaxWidth().heightIn(min = 48.dp).alpha(if (busy) 0.6f else 1f).testTag("main"),
                    ButtonKind.Primary, enabled = !busy, radius = 14.dp,
                ) {
                    Glyph(icon, 20.dp)
                    Label(name, inter(15f, 700))
                }
                if (canKeep) {
                    Spacer(Modifier.height(10.dp))
                    Act(R.drawable.ic_list_remove, "Remove from the list", "What is already downloaded stays on $pc.", busy) {
                        act(row, DownloadAsk.cancelAndKeep(row.id))
                        close()
                    }
                    Act(R.drawable.ic_trash, "Delete the file too", null, busy, danger = true, last = true) { ask(Sure.Delete) }
                } else {
                    // This PC can only cancel one together with its file.
                    Act(R.drawable.ic_trash, "Cancel download", null, busy, danger = true, last = true) { ask(Sure.Cancel) }
                }
            }
        }
    }
}

/** "zip file", or "archive" when the name does not say which kind. */
internal fun kindOf(name: String): String =
    name.substringAfterLast('.', "").lowercase().takeIf { it.length in 1..4 && it.all { c -> c in 'a'..'z' || c in '0'..'9' } }
        ?.let { "$it file" } ?: "archive"

@Composable
private fun Problem(text: String) = Label(
    text, inter(13f, 550), Modifier.padding(top = 10.dp).testTag("sheet said").semantics { liveRegion = LiveRegionMode.Polite },
    LocalColors.current.danger,
)

/** The password of an archive. It is here only until it is sent, and nowhere saved. */
@Composable
private fun Password(row: Download, asked: AskedPassword, busy: Boolean, act: (Download, DownloadAsk) -> Unit) {
    val colors = LocalColors.current
    val field = remember { TextFieldState() }
    DisposableEffect(field) { onDispose { field.clearText() } }
    fun send() {
        if (field.text.isEmpty() || busy) return
        act(row, DownloadAsk.unpack(row.id, asked.delete, field.text.toString()))
        field.clearText()
    }
    Column(Modifier.padding(bottom = 8.dp), Arrangement.spacedBy(8.dp)) {
        Label(
            if (asked.wrong) "The password is wrong. Try another one." else "The archive needs a password.", inter(13f, 600),
            Modifier.semantics { liveRegion = LiveRegionMode.Polite }, if (asked.wrong) colors.danger else colors.text,
        )
        BasicSecureTextField(
            field, Modifier.fillMaxWidth().testTag("password").semantics { contentDescription = "Password of the archive" },
            textStyle = inter(15f, 550).copy(color = colors.text), cursorBrush = SolidColor(colors.accent),
            onKeyboardAction = { send() },
            decorator = { inner ->
                Box(
                    Modifier.clip(RoundedCornerShape(12.dp)).background(colors.card)
                        .border(1.dp, colors.line, RoundedCornerShape(12.dp)).heightIn(min = 48.dp).padding(horizontal = 14.dp),
                    Alignment.CenterStart,
                ) { inner() }
            },
        )
        Button(
            ::send, Modifier.fillMaxWidth().heightIn(min = 48.dp), ButtonKind.Primary,
            enabled = !busy && field.text.isNotEmpty(), radius = 14.dp,
        ) { Label(if (asked.delete) "Unpack and delete" else "Unpack", inter(15f, 700)) }
    }
}

@Composable
private fun Act(
    icon: Int, title: String, more: String?, busy: Boolean, danger: Boolean = false, last: Boolean = false, onClick: () -> Unit,
) {
    val colors = LocalColors.current
    val ink = if (danger) colors.danger else colors.text
    Row(
        Modifier.fillMaxWidth().clickable(enabled = !busy, role = Role.Button, onClick = onClick)
            .alpha(if (busy) 0.5f else 1f).heightIn(min = 56.dp).padding(vertical = 10.dp, horizontal = 4.dp),
        Arrangement.spacedBy(14.dp), Alignment.CenterVertically,
    ) {
        Glyph(icon, 22.dp, ink)
        Column(Modifier.weight(1f)) {
            Label(title, inter(14f, 650), color = ink)
            if (more != null) Label(more, figures(12f, 450), Modifier.padding(top = 2.dp), colors.muted)
        }
    }
    if (!last) Box(Modifier.fillMaxWidth().height(1.dp).background(colors.line))
}

/** "When all downloads finish": three choices. */
@Composable
internal fun ColumnScope.AfterContent(after: After, pc: String, choose: (AfterAction) -> Unit) {
    val colors = LocalColors.current
    Label("When all downloads finish", inter(20f, 700))
    Label(
        "Before sleep or shut down, $pc counts down 60 seconds. You can cancel there or here.",
        inter(13f, 450, 1.4f), Modifier.padding(top = 6.dp, bottom = 10.dp), colors.muted,
    )
    Column(Modifier.selectableGroup()) {
        AfterAction.entries.forEach { one ->
            val on = after.action == one
            Box(Modifier.fillMaxWidth().height(1.dp).background(colors.line))
            Row(
                Modifier.fillMaxWidth().selectable(on, role = Role.RadioButton) { choose(one) }.heightIn(min = 56.dp).padding(horizontal = 4.dp),
                Arrangement.spacedBy(14.dp), Alignment.CenterVertically,
            ) {
                Box(Modifier.size(20.dp).border(2.dp, if (on) colors.accent else colors.muted, CircleShape), Alignment.Center) {
                    if (on) Box(Modifier.size(10.dp).clip(CircleShape).background(colors.accent))
                }
                Label(
                    when (one) {
                        AfterAction.Nothing -> "Do nothing"
                        AfterAction.Sleep -> "Put $pc to sleep"
                        AfterAction.ShutDown -> "Shut down $pc"
                    },
                    inter(14f, 650),
                )
            }
        }
    }
}
