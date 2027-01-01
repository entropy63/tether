package app.tether.phone.ui.downloads

import android.content.ClipboardManager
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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import app.tether.phone.R
import app.tether.phone.clip.ForDownload
import app.tether.phone.link.DownloadLook
import app.tether.phone.link.LookFile
import app.tether.phone.link.LookFolder
import app.tether.phone.link.LookStep
import app.tether.phone.link.LookUi
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Choice
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.Sheet
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

class AddActions(
    val check: (String) -> Unit = {},
    val folder: (Int) -> Unit = {},
    val turn: (Int) -> Unit = {},
    val turnAll: (Boolean) -> Unit = {},
    val more: () -> Unit = {},
    val download: () -> Unit = {},
    val close: () -> Unit = {},
)

/** "Add download". The look lives as long as this sheet: closing it ends the look on the PC too. */
@Composable
fun AddDownloadSheet(
    pcName: String, newLook: () -> DownloadLook,
    /** Begun at once: something that was shared. */
    begin: (DownloadLook) -> Unit = {},
    /** What stands in the field when that look fails. */
    link: String = "",
    /** Where it can go instead when it fails. */
    clipboard: (() -> Unit)? = null,
    added: () -> Unit = {},
    close: () -> Unit,
) {
    val look = remember { newLook().also(begin) }
    DisposableEffect(look) { onDispose { look.stop() } }
    LifecycleStartEffect(look) {
        look.seen = true
        onStopOrDispose { look.seen = false }
    }
    val ui by look.ui.collectAsState()
    // What could not be added is told of first.
    if (ui.step == LookStep.Added && ui.missing == 0) {
        LaunchedEffect(Unit) {
            added()
            close()
        }
    }
    // Not in saved state: a link is nobody else's business.
    val field = remember { TextFieldState(link) }
    Sheet(onDismiss = close) {
        AddContent(
            ui, field, pcName,
            AddActions(look::link, look::folder, look::turn, look::turnAll, look::more, look::download, close),
        )
        if (clipboard != null && ui.step == LookStep.Link && ui.why != null) {
            Button(clipboard, Modifier.padding(top = 10.dp).fillMaxWidth().heightIn(min = 48.dp), radius = 14.dp) {
                Glyph(R.drawable.ic_clipboard, 20.dp)
                Label("Send to the clipboard", inter(15f, 700))
            }
        }
    }
}

@Composable
fun ColumnScope.AddContent(ui: LookUi, field: TextFieldState, pc: String, actions: AddActions) {
    when (ui.step) {
        LookStep.Link -> LinkStep(ui.why, field, pc, actions)
        LookStep.Looking -> Looking(pc, actions.close)
        LookStep.Ready -> Found(ui, pc, actions)
        LookStep.Added -> if (ui.missing > 0) Missing(ui, pc, actions.close) else Found(ui, pc, actions)
    }
}

/** The PC has begun, and not with everything. */
@Composable
private fun Missing(ui: LookUi, pc: String, close: () -> Unit) {
    Label(
        missingText(ui.missing, ui.missing + ui.added), inter(20f, 700), Modifier.semantics { liveRegion = LiveRegionMode.Polite },
    )
    Label(
        if (ui.added == 0) "Nothing is being downloaded. Gopeed Custom on $pc may say why." else "The rest is being downloaded on $pc.",
        inter(14f, 450, 1.4f), Modifier.padding(top = 6.dp), LocalColors.current.muted,
    )
    Buttons(close, cancel = "Close")
}

@Composable
private fun LinkStep(why: String?, field: TextFieldState, pc: String, actions: AddActions) {
    val colors = LocalColors.current
    val context = LocalContext.current
    var bad by remember { mutableStateOf(false) }
    fun check() {
        val link = DownloadLook.linkIn(field.text.toString())
        bad = link == null
        if (link != null) actions.check(link)
    }
    Column(Modifier.imePadding()) {
        Label("Add download", inter(20f, 700))
        Label("Link", inter(12.5f, 650), Modifier.padding(top = 16.dp, bottom = 6.dp), colors.muted)
        BasicTextField(
            field, Modifier.fillMaxWidth().testTag("link").semantics { contentDescription = "Link" },
            textStyle = inter(14f, 550).copy(color = colors.text, textDirection = TextDirection.Ltr),
            cursorBrush = SolidColor(colors.accent),
            lineLimits = TextFieldLineLimits.SingleLine,
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go),
            onKeyboardAction = { check() },
            decorator = { inner ->
                Row(
                    Modifier.clip(RoundedCornerShape(12.dp)).background(colors.card).border(1.dp, colors.line, RoundedCornerShape(12.dp))
                        .heightIn(min = 52.dp).padding(start = 14.dp, end = 2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(Modifier.weight(1f)) { inner() }
                    if (field.text.isEmpty()) {
                        Button(
                            {
                                // Read only now, by this tap.
                                val clip = runCatching {
                                    context.getSystemService(ClipboardManager::class.java).primaryClip?.getItemAt(0)?.text
                                }.getOrNull()
                                bad = clip.isNullOrBlank()
                                if (clip != null) field.setTextAndPlaceCursorAtEnd(clip.toString().trim())
                            },
                            Modifier.heightIn(min = 48.dp), radius = 10.dp,
                        ) { Label("Paste", inter(13.5f, 650)) }
                    } else {
                        Box(
                            Modifier.size(48.dp).clip(RoundedCornerShape(10.dp)).clickable(role = Role.Button) { field.clearText() },
                            Alignment.Center,
                        ) { Glyph(R.drawable.ic_close, 18.dp, description = "Clear") }
                    }
                }
            },
        )
        val problem = if (bad) whyText("bad_link", pc) else why?.let { whyText(it, pc) }
        Label(
            problem ?: "$pc looks at the link first. Nothing downloads yet.", inter(13f, if (problem != null) 550 else 450),
            Modifier.padding(top = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
            if (problem != null) colors.danger else colors.muted,
        )
        Buttons(actions.close, "Check link", enabled = field.text.isNotBlank(), onGo = ::check)
    }
}

@Composable
private fun Looking(pc: String, close: () -> Unit) {
    val colors = LocalColors.current
    Label("Add download", inter(20f, 700))
    Row(Modifier.padding(top = 16.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        CircularProgressIndicator(Modifier.size(22.dp), color = colors.accent, strokeWidth = 3.dp, trackColor = colors.raise)
        Label("$pc is looking at the link", inter(14f, 600), Modifier.semantics { liveRegion = LiveRegionMode.Polite })
    }
    Label("A magnet link can take a long time. Cancel stops looking.", inter(13f, 450), Modifier.padding(top = 12.dp), colors.muted)
    Buttons(close)
}

@Composable
private fun Found(ui: LookUi, pc: String, actions: AddActions) {
    val colors = LocalColors.current
    val found = ui.found ?: return
    if (found.webPage) {
        Label("This is a web page", inter(20f, 700))
        Label(
            "$pc got a web page instead of a file. Often it is a page to sign in at. Open the link in a browser and look for the file's own link.",
            inter(14f, 450, 1.4f), Modifier.padding(top = 6.dp), colors.muted,
        )
        return Buttons(actions.close)
    }
    Text(
        found.name.ifBlank { "New download" }, style = inter(18f, 700).copy(textDirection = TextDirection.Content),
        maxLines = 4, overflow = TextOverflow.Ellipsis,
    )
    val about = listOfNotNull("Torrent".takeIf { found.torrent }, found.size?.let(::bytesText) ?: "Size not known")
    Label(about.joinToString(" · "), figures(13f, 450), Modifier.padding(top = 4.dp), colors.muted)
    if (found.folders.isEmpty()) {
        Label(
            "Gopeed Custom has no folder to download to. Set one there first, on $pc.", inter(14f, 550, 1.4f),
            Modifier.padding(top = 14.dp), colors.danger,
        )
        return Buttons(actions.close)
    }
    Label("Folder on $pc", inter(12.5f, 650), Modifier.padding(top = 16.dp, bottom = 6.dp), colors.muted)
    Folders(found.folders, ui.folder, actions.folder)
    if (found.torrent && found.count > 0) Files(ui, actions)
    ui.why?.let {
        Label(
            whyText(it, pc), inter(13f, 550), Modifier.padding(top = 10.dp).semantics { liveRegion = LiveRegionMode.Polite },
            colors.danger,
        )
    }
    val some = found.count == 0 || ui.ticks.count(found.count) > 0
    Buttons(actions.close, "Download", R.drawable.ic_download, some && ui.folder != null && !ui.adding, onGo = actions.download)
}

/** Very large text: two things no longer fit beside each other. */
@Composable
private fun big() = LocalDensity.current.fontScale > 1.3f

@Composable
private fun Folders(folders: List<LookFolder>, chosen: Int?, choose: (Int) -> Unit) {
    // Very large text: a name needs the row.
    val each = if (big()) 1 else 3
    Column(Modifier.selectableGroup(), Arrangement.spacedBy(8.dp)) {
        folders.chunked(each).forEach { row ->
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                row.forEach { folder ->
                    val on = folder.n == chosen
                    Choice(on, { choose(folder.n) }, Modifier.weight(1f).heightIn(min = 48.dp)) {
                        Row(Modifier.padding(horizontal = 4.dp), Arrangement.spacedBy(5.dp), Alignment.CenterVertically) {
                            if (on) Glyph(R.drawable.ic_check, 14.dp)
                            Label(folder.name, inter(12.5f, 650), Modifier.weight(1f, fill = false), align = TextAlign.Center, lines = 2)
                        }
                    }
                }
                repeat(each - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

@Composable
private fun Files(ui: LookUi, actions: AddActions) {
    val colors = LocalColors.current
    val found = ui.found ?: return
    val count = ui.ticks.count(found.count)
    if (big()) Label("Files", inter(12.5f, 650), Modifier.padding(top = 10.dp), colors.muted)
    Row(Modifier.padding(top = if (big()) 0.dp else 10.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        if (!big()) Label("Files", inter(12.5f, 650), Modifier.weight(1f), colors.muted)
        Label(
            "$count of ${found.count} ticked" + (ui.ticked?.let { " · " + bytesText(it) } ?: ""), figures(12.5f, 650),
            (if (big()) Modifier.weight(1f) else Modifier).testTag("ticked"), colors.muted,
        )
        val all = count == found.count
        Button({ actions.turnAll(!all) }, Modifier.heightIn(min = 48.dp), radius = 10.dp) {
            Label(if (all) "None" else "All", inter(12.5f, 650))
        }
    }
    LazyColumn(Modifier.fillMaxWidth().heightIn(max = 300.dp).testTag("files")) {
        items(found.files, key = { it.n }) { FileRow(it, it.n in ui.ticks) { actions.turn(it.n) } }
        if (found.page < found.pages) {
            item(key = "more") {
                LaunchedEffect(found.page) { actions.more() }
                Label("Loading more…", inter(12.5f, 450), Modifier.padding(vertical = 14.dp), colors.muted)
            }
        }
    }
}

@Composable
private fun FileRow(file: LookFile, on: Boolean, turn: () -> Unit) {
    val colors = LocalColors.current
    val box = RoundedCornerShape(5.dp)
    Row(
        Modifier.fillMaxWidth().toggleable(on, role = Role.Checkbox) { turn() }.heightIn(min = 48.dp),
        Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
    ) {
        Box(
            Modifier.size(20.dp).clip(box).background(if (on) colors.accent else colors.window)
                .border(1.5.dp, if (on) colors.accent else colors.muted, box),
            Alignment.Center,
        ) { if (on) Glyph(R.drawable.ic_check, 14.dp, colors.onAccent) }
        Text(
            file.name.ifBlank { "File ${file.n + 1}" }, Modifier.weight(1f),
            style = inter(13.5f, 600).copy(textDirection = TextDirection.Content),
            maxLines = 1, overflow = TextOverflow.MiddleEllipsis,
        )
        file.size?.let { Label(bytesText(it), figures(12.5f, 450), color = colors.muted, lines = 1) }
    }
}

/** What was shared can be downloaded on the PC, or go to the clipboard as everything else does. */
@Composable
fun ShareSheet(
    what: ForDownload, pcName: String,
    /** `null`: this PC shows no downloads now, and [why] says so. */
    download: (() -> Unit)?,
    clipboard: () -> Unit, close: () -> Unit,
    why: String = "",
) {
    Sheet(onDismiss = close) {
        val (title, about) = when (what) {
            is ForDownload.Link -> "Send link to $pcName" to what.shown
            is ForDownload.Torrent -> "Send torrent to $pcName" to what.name.ifBlank { "A torrent file" }
        }
        Label(title, inter(20f, 700))
        Text(
            about, Modifier.padding(top = 6.dp, bottom = if (download != null) 18.dp else 6.dp), LocalColors.current.muted,
            style = inter(13f, 450).copy(textDirection = TextDirection.Content), maxLines = 4, overflow = TextOverflow.Ellipsis,
        )
        if (download != null) {
            Button(download, Modifier.padding(bottom = 10.dp).fillMaxWidth().heightIn(min = 48.dp), ButtonKind.Primary, radius = 14.dp) {
                Glyph(R.drawable.ic_download, 20.dp)
                Label("Download on $pcName", inter(15f, 700))
            }
        } else {
            Label(why, inter(13f, 550), Modifier.padding(bottom = 18.dp))
        }
        Button(clipboard, Modifier.fillMaxWidth().heightIn(min = 48.dp), radius = 14.dp) {
            Glyph(R.drawable.ic_clipboard, 20.dp)
            Label("Send to the clipboard", inter(15f, 700))
        }
    }
}

/** "Cancel", and beside it what goes on. */
@Composable
private fun Buttons(
    close: () -> Unit, go: String? = null, icon: Int? = null, enabled: Boolean = true, cancel: String = "Cancel", onGo: () -> Unit = {},
) {
    val no: @Composable (Modifier) -> Unit = { at ->
        Button(close, at.heightIn(min = 48.dp), radius = 14.dp) { Label(cancel, inter(15f, 700)) }
    }
    val goOn: @Composable (Modifier) -> Unit = { at ->
        Button(
            onGo, at.heightIn(min = 48.dp).alpha(if (enabled) 1f else 0.42f).testTag("go"),
            ButtonKind.Primary, enabled, radius = 14.dp,
        ) {
            if (icon != null) Glyph(icon, 20.dp)
            Label(go.orEmpty(), inter(15f, 700))
        }
    }
    if (big()) {
        Column(Modifier.padding(top = 20.dp), Arrangement.spacedBy(10.dp)) {
            if (go != null) goOn(Modifier.fillMaxWidth())
            no(Modifier.fillMaxWidth())
        }
    } else {
        Row(Modifier.padding(top = 20.dp), Arrangement.spacedBy(10.dp)) {
            no(Modifier.weight(1f))
            if (go != null) goOn(Modifier.weight(1f))
        }
    }
}
