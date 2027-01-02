package app.tether.phone.ui.downloads

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.BiasAlignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import app.tether.phone.R
import app.tether.phone.link.After
import app.tether.phone.link.AfterAction
import app.tether.phone.link.AfterPhase
import app.tether.phone.link.AskedPassword
import app.tether.phone.link.DeskUi
import app.tether.phone.link.Download
import app.tether.phone.link.DownloadAsk
import app.tether.phone.link.DownloadLook
import app.tether.phone.link.DownloadState
import app.tether.phone.link.DownloadsAre
import app.tether.phone.link.DownloadsDesk
import app.tether.phone.link.DownloadsList
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Phase
import app.tether.phone.link.Refused
import app.tether.phone.link.UnpackState
import app.tether.phone.link.finishedOf
import app.tether.phone.ui.BottomFade
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Dot
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.LocalBottomCover
import app.tether.phone.ui.LocalPcInBar
import app.tether.phone.ui.PAGE_TITLE
import app.tether.phone.ui.PageHeader
import app.tether.phone.ui.Sheet
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.Tile
import app.tether.phone.ui.headerChip
import app.tether.phone.ui.home.GAP
import app.tether.phone.ui.home.ThinBar
import app.tether.phone.ui.home.homeColumns
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import app.tether.phone.ui.touchAround
import androidx.compose.material3.Text
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow

private val SIDES = 14.dp

/**
 * For words with figures in them. On a phone that is read from right to left, "3.3 of 6.0 GB" would otherwise
 * begin with its end.
 */
internal fun figures(size: Float, weight: Int) = inter(size, weight).copy(textDirection = TextDirection.Content)

/** So long something that did not work is told of. */
private const val SAID_MS = 12_000L

/** What the button "Add download" takes of the page. */
private val ADD_HIGH = 58.dp

class DownloadsActions(
    val back: () -> Unit = {},
    val start: () -> Unit = {},
    /** The one button of a row. */
    val act: (Download, DownloadAsk) -> Unit = { _, _ -> },
    val loadMore: () -> Unit = {},
    val after: (AfterAction) -> Unit = {},
    /** Another sheet was opened. */
    val forget: () -> Unit = {},
    val add: () -> Unit = {},
    /** What was refused has been on the screen for long enough. */
    val said: (Refused) -> Unit = {},
)

/** The page Downloads. The PC is asked only while it is on the screen, the app is in front and the PC has downloads. */
@Composable
fun DownloadsTab(link: LinkUi, newDesk: () -> DownloadsDesk, newLook: () -> DownloadLook, back: () -> Unit) {
    val online = link.phase == Phase.Online && link.state != null
    val may = online && link.state.downloads != null
    var desk by remember { mutableStateOf<DownloadsDesk?>(null) }
    // The app is left to copy a password: back here, it is still asked for.
    var asked by remember { mutableStateOf<AskedPassword?>(null) }
    LifecycleStartEffect(may) {
        desk = if (may) newDesk().also { it.goOn(asked); it.start() } else null
        onStopOrDispose {
            desk?.let {
                asked = it.ui.value.asked
                it.stop()
            }
            desk = null
        }
    }
    val none = remember { MutableStateFlow<DownloadsList?>(null) }
    val nothing = remember { MutableStateFlow(DeskUi()) }
    val list by (desk?.list ?: none).collectAsState()
    val ui by (desk?.ui ?: nothing).collectAsState()
    val told = list?.takeIf { it.are == DownloadsAre.Listed && !it.more }
    LaunchedEffect(desk, told?.finished, told?.gone, told?.whole) { told?.let { desk?.heard(it) } }
    var adding by remember { mutableStateOf(false) }
    // A look needs a PC that is there; one that went away says so in the sheet.
    if (adding) AddDownloadSheet(link.pcName.ifBlank { "Your PC" }, newLook) { adding = false }
    DownloadsScreen(
        list, ui, link.pcName.ifBlank { "Your PC" }, online,
        DownloadsActions(
            back,
            start = { desk?.startGopeed() },
            act = { row, ask -> desk?.act(row.id, ask) },
            loadMore = { desk?.loadMore() },
            after = { desk?.after(it) },
            forget = { desk?.forget() },
            add = { adding = true },
            said = { desk?.said(it) },
        ),
    )
}

@Composable
fun DownloadsScreen(
    /** `null`: the PC has not answered yet. */
    list: DownloadsList?,
    ui: DeskUi,
    pcName: String,
    online: Boolean,
    actions: DownloadsActions,
    modifier: Modifier = Modifier,
) {
    val cover = LocalBottomCover.current
    val quiet = quiet(list, ui, pcName, online)
    /** The download whose sheet is open. */
    var held by remember { mutableStateOf<String?>(null) }
    var choosing by remember { mutableStateOf(false) }
    val open = { row: Download ->
        actions.forget()
        held = row.id
    }
    Box(modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize().padding(top = 6.dp)) {
            Header(pcName, online, actions.back)
            // Also over an empty list: this is the only way here to stop it.
            if (online && list?.are == DownloadsAre.Listed && list.after.phase == AfterPhase.Counting) {
                Counting(list.after, pcName, ui.choosing) { actions.after(AfterAction.Nothing) }
            }
            // The sheet of that download says it itself.
            val refused = ui.refused?.takeIf { held == null || it.id != held }
            if (refused != null) {
                LaunchedEffect(refused) {
                    delay(SAID_MS)
                    actions.said(refused)
                }
            }
            val said = ui.stayed?.let {
                (if (it.files == 1) "1 file stayed on $pcName. " else "${it.files} files stayed on $pcName. ") + whyText(it.why, pcName)
            } ?: refused?.let { whyText(it.why, pcName) }
            if (said != null) {
                Label(
                    said, inter(13f, 550),
                    Modifier.fillMaxWidth().padding(horizontal = SIDES + 14.dp, vertical = 8.dp)
                        .semantics { liveRegion = LiveRegionMode.Polite },
                    LocalColors.current.danger,
                )
            }
            if (quiet != null) {
                QuietPage(quiet, actions.start, Modifier.weight(1f))
            } else if (list != null) {
                val done = remember(list, ui.finished) { finishedOf(list, ui.finished) }
                // The button lies over the end of the list.
                val under = PaddingValues(bottom = 20.dp + cover + ADD_HIGH)
                if (homeColumns() == 2) {
                    Row(Modifier.weight(1f).padding(horizontal = SIDES), Arrangement.spacedBy(GAP)) {
                        LazyColumn(Modifier.weight(1f).testTag("active"), contentPadding = under, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            active(list, ui, actions, open) { choosing = true }
                        }
                        Finished(Modifier.weight(1f), under, done, ui, actions.loadMore, open)
                    }
                } else {
                    Finished(Modifier.weight(1f).padding(horizontal = SIDES), under, done, ui, actions.loadMore, open) {
                        active(list, ui, actions, open) { choosing = true }
                    }
                }
            }
        }
        if (list?.are == DownloadsAre.Listed && online) {
            BottomFade(ADD_HIGH)
            Button(
                actions.add,
                Modifier.align(Alignment.BottomCenter).padding(start = SIDES, end = SIDES, bottom = cover + 10.dp)
                    .widthIn(max = 480.dp).fillMaxWidth().heightIn(min = 48.dp).testTag("add"),
                ButtonKind.Primary, radius = 14.dp,
            ) {
                Glyph(R.drawable.ic_plus, 20.dp)
                Label("Add download", inter(15f, 700))
            }
        }
    }
    Sheets(list, ui, pcName, quiet?.title, held, choosing, actions) {
        held = null
        choosing = false
    }
}

private class LastRow(var row: Download? = null, var canKeep: Boolean = false)

@Composable
private fun Sheets(
    list: DownloadsList?, ui: DeskUi, pc: String,
    /** What the page says instead of a list. */
    quiet: String?,
    held: String?, choosing: Boolean, actions: DownloadsActions, close: () -> Unit,
) {
    /** The open one as it was last known. Without a list, as after a look at another app, its sheet waits. */
    val last = remember { LastRow() }
    if (held == null && !choosing) return
    val known = held?.let { id ->
        // What was loaded before can still hold one that has left the list.
        list?.rows?.get(id) ?: ui.finished.firstOrNull { it.id == id && list?.gone?.contains(id) != true }
    }
    val canKeep = list?.canKeep ?: last.canKeep
    if (known != null) SideEffect {
        last.row = known
        last.canKeep = canKeep
    }
    // Everything unfinished is told at once; the finished ones come page by page.
    val waits = held != null && (list == null || known == null && held !in list.gone && (list.more || !ui.loaded))
    val row = known ?: last.row?.takeIf { waits && it.id == held }
    val away = list != null && list.are != DownloadsAre.Listed
    // It is gone, or the list is.
    if (away || if (held != null) row == null else list == null) {
        LaunchedEffect(Unit) { close() }
        return
    }
    if (row != null) {
        RowSheet(
            row, waits || row.id in ui.busy, ui.refused?.takeIf { it.id == row.id }?.why, ui.asked, pc, actions.act, close,
            // What the page behind it says.
            waiting = quiet.takeIf { waits },
            canKeep = canKeep,
        )
    } else if (list != null) {
        Sheet(onDismiss = close) {
            AfterContent(list.after, pc) {
                actions.after(it)
                close()
            }
        }
    }
}

@Composable
private fun Header(pcName: String, online: Boolean, back: () -> Unit) {
    val colors = LocalColors.current
    TextUpTo {
        PageHeader(Modifier.padding(start = 8.dp, end = SIDES + 4.dp), sides = 0.dp, gap = 6.dp, under = 6.dp) {
            Box(
                Modifier.touchAround().size(48.dp).clip(RoundedCornerShape(14.dp)).clickable(role = Role.Button, onClick = back),
                Alignment.Center,
            ) { Glyph(R.drawable.ic_back, 24.dp, description = "Back") }
            Label("Downloads", PAGE_TITLE, Modifier.semantics { heading() }, lines = 1)
            if (!LocalPcInBar.current) BoxWithConstraints(Modifier.weight(1f), Alignment.CenterEnd) {
                val named = maxWidth >= 76.dp
                Row(
                    Modifier.headerChip(colors.card)
                        .then(if (named) Modifier else Modifier.semantics { contentDescription = pcName }),
                    Arrangement.spacedBy(7.dp),
                    Alignment.CenterVertically,
                ) {
                    Dot(if (online) colors.ok else colors.muted)
                    if (named) Label(pcName, inter(12.5f, 650), color = colors.muted, lines = 1)
                }
            }
        }
    }
}

private fun LazyListScope.active(
    list: DownloadsList, ui: DeskUi, actions: DownloadsActions, open: (Download) -> Unit, choose: () -> Unit,
) {
    items(list.active, key = { "a " + it.id }) { ActiveRow(it, it.id in ui.busy, actions.act, open) }
    if (list.after.can) {
        item(key = "after") {
            val what = when (list.after.action) {
                AfterAction.Nothing -> "do nothing"
                AfterAction.Sleep -> "sleep"
                AfterAction.ShutDown -> "shut down"
                null -> "something else"
            }
            AfterLine(list.after, what, choose)
        }
    }
}

@Composable
private fun Finished(
    modifier: Modifier, under: PaddingValues, rows: List<Download>, ui: DeskUi, loadMore: () -> Unit,
    open: (Download) -> Unit,
    above: LazyListScope.() -> Unit = {},
) {
    val scroll = rememberLazyListState()
    LazyColumn(modifier.testTag("finished"), scroll, under, verticalArrangement = Arrangement.spacedBy(6.dp)) {
        above()
        if (rows.isNotEmpty()) {
            item(key = "title") {
                Label(
                    "Finished", inter(12.5f, 650),
                    Modifier.padding(start = 14.dp, top = 8.dp).semantics { heading() }, LocalColors.current.muted,
                )
            }
        }
        items(rows, key = { "f " + it.id }) { FinishedRow(it, it.id in ui.busy, open) }
        if (ui.more) {
            item(key = "more") {
                // On the screen: the person has scrolled to the end of what is here.
                LaunchedEffect(rows.size) { loadMore() }
                Label("Loading more…", inter(12.5f, 450), Modifier.padding(14.dp), LocalColors.current.muted)
            }
        }
    }
}

/** A name is of any language, and does not turn what stands beside it. Of one too long the ending stays. */
@Composable
internal fun Name(download: Download, modifier: Modifier = Modifier, size: Float = 14f, whole: Boolean = false) {
    val large = whole || LocalDensity.current.fontScale > 1.3f
    Text(
        nameOf(download), modifier,
        style = inter(size, 650).copy(textDirection = TextDirection.Content),
        // The middle can only be left out of one line.
        maxLines = if (whole) 6 else if (large) 3 else 1,
        overflow = if (large) TextOverflow.Ellipsis else TextOverflow.MiddleEllipsis,
    )
}

@Composable
private fun ActiveRow(row: Download, busy: Boolean, act: (Download, DownloadAsk) -> Unit, open: (Download) -> Unit) {
    val colors = LocalColors.current
    val still = row.state != DownloadState.Downloading && !row.unpacking
    val large = LocalDensity.current.fontScale > 1.3f
    val failed = row.state == DownloadState.Failed
    Tile(Modifier.fillMaxWidth().testTag("row"), padding = PaddingValues(0.dp)) {
        Row(
            // While it unpacks there is nothing to do with it.
            Modifier.clickable(enabled = !row.unpacking, onClickLabel = "Open") { open(row) }
                .padding(start = 14.dp, end = 9.dp, top = 9.dp, bottom = 9.dp),
            Arrangement.spacedBy(12.dp),
            // Beside several lines the button stands with the name.
            if (large) Alignment.Top else Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Name(row, Modifier.weight(1f, fill = false))
                    if (row.torrent && !large) Torrent()
                }
                if (row.torrent && large) Torrent()
                val part = if (row.unpacking) row.unpack?.percent?.let { it / 100f } else row.part
                if (part != null && !failed && row.state != DownloadState.Waiting) {
                    ThinBar(part, Modifier.padding(vertical = 6.dp), if (still) colors.muted else colors.accent)
                }
                val (word, rest) = rowText(row)
                val first = SpanStyle(if (failed) colors.danger else colors.text, fontWeight = FontWeight(650))
                Text(
                    buildAnnotatedString {
                        withStyle(first) { append(word) }
                        if (word.isNotEmpty() && rest.isNotEmpty()) append(" · ")
                        append(if (large) unbroken(rest) else rest)
                    },
                    color = colors.muted, style = figures(12f, 450),
                )
                if (failed && large) TryAgain(row, busy, Modifier.fillMaxWidth().padding(top = 8.dp), act)
            }
            when {
                row.unpacking || row.state == DownloadState.Unknown -> {}
                failed -> if (!large) TryAgain(row, busy, Modifier, act)
                row.state == DownloadState.Paused -> RowButton(R.drawable.ic_play, "Resume ${nameOf(row)}", busy) {
                    act(row, DownloadAsk.goOn(row.id))
                }
                else -> RowButton(R.drawable.ic_pause, "Pause ${nameOf(row)}", busy) { act(row, DownloadAsk.pause(row.id)) }
            }
        }
    }
}

@Composable
private fun Torrent() {
    val colors = LocalColors.current
    Label(
        "Torrent", inter(11f, 600),
        Modifier.clip(RoundedCornerShape(5.dp)).background(colors.raise).padding(horizontal = 6.dp, vertical = 2.dp), colors.muted,
    )
}

@Composable
private fun RowButton(icon: Int, name: String, busy: Boolean, onClick: () -> Unit) {
    Button(onClick, Modifier.size(48.dp).semantics { contentDescription = name }, enabled = !busy, radius = 12.dp, padding = PaddingValues(0.dp)) {
        Glyph(icon, 20.dp, if (busy) LocalColors.current.muted else LocalColors.current.text)
    }
}

@Composable
private fun TryAgain(row: Download, busy: Boolean, modifier: Modifier, act: (Download, DownloadAsk) -> Unit) {
    Button(
        { act(row, DownloadAsk.tryAgain(row.id)) },
        modifier.heightIn(min = 48.dp).semantics { contentDescription = "Try again ${nameOf(row)}" },
        enabled = !busy, radius = 12.dp,
    ) {
        Glyph(R.drawable.ic_restart, 18.dp)
        Label("Try again", inter(13f, 650))
    }
}

@Composable
private fun FinishedRow(row: Download, busy: Boolean, open: (Download) -> Unit) {
    val colors = LocalColors.current
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).clickable(enabled = !busy, onClickLabel = "Open") { open(row) }
            .alpha(if (busy) 0.5f else 1f).testTag("done").heightIn(min = 48.dp).padding(horizontal = 14.dp, vertical = 5.dp),
        Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Name(row)
            val about = doneText(row)
            Label(if (LocalDensity.current.fontScale > 1.3f) unbroken(about) else about, figures(12f, 450), Modifier.padding(top = 1.dp), colors.muted)
        }
        Glyph(R.drawable.ic_chevron, 18.dp, colors.muted)
    }
}

@Composable
private fun AfterLine(after: After, what: String, choose: () -> Unit) {
    val colors = LocalColors.current
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).clickable(role = Role.Button, onClickLabel = "Change", onClick = choose)
            .testTag("after").heightIn(min = 48.dp).padding(horizontal = 14.dp, vertical = 8.dp),
        Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(
                buildAnnotatedString {
                    append("When all downloads finish: ")
                    withStyle(SpanStyle(colors.text, fontWeight = FontWeight(650))) { append(what) }
                },
                color = colors.muted, style = inter(13f, 500),
            )
            val more = when {
                after.failed -> "The last time it did not work."
                after.phase == AfterPhase.Waiting && after.paused == 1 -> "1 paused download holds it up."
                after.phase == AfterPhase.Waiting && after.paused > 1 -> "${after.paused} paused downloads hold it up."
                else -> null
            }
            if (more != null) Label(more, inter(12f, 450), Modifier.padding(top = 2.dp), if (after.failed) colors.danger else colors.muted)
        }
        Glyph(R.drawable.ic_chevron, 18.dp, colors.muted)
    }
}

/** The PC is about to sleep or shut down. */
@Composable
private fun Counting(after: After, pc: String, pressed: Boolean, cancel: () -> Unit) {
    val colors = LocalColors.current
    Row(
        Modifier.fillMaxWidth().padding(horizontal = SIDES).padding(bottom = 8.dp).clip(RoundedCornerShape(14.dp))
            .background(colors.warnFill).testTag("counting").padding(start = 14.dp, end = 8.dp, top = 6.dp, bottom = 6.dp),
        Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
    ) {
        val does = when (after.action) {
            AfterAction.Sleep -> "goes to sleep"
            AfterAction.ShutDown -> "shuts down"
            else -> "does something"
        }
        Label("$pc $does in ${after.seconds} s", inter(14f, 650), Modifier.weight(1f), colors.warn)
        Button(cancel, Modifier.heightIn(min = 48.dp).alpha(if (pressed) 0.42f else 1f), enabled = !pressed, radius = 12.dp) { Label("Cancel", inter(14f, 650)) }
    }
}

/** The page without a list: what is the matter, and what can be done. */
@Composable
private fun QuietPage(quiet: Quiet, start: () -> Unit, modifier: Modifier) {
    val colors = LocalColors.current
    // Above the middle, as the eye looks for it; it scrolls when very large text does not fit.
    Box(modifier.fillMaxWidth().padding(bottom = LocalBottomCover.current), BiasAlignment(0f, -0.6f)) { Column(
        Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 40.dp),
        Arrangement.spacedBy(6.dp),
        Alignment.CenterHorizontally,
    ) {
        Label(
            quiet.title, inter(16f, 700), Modifier.semantics { liveRegion = LiveRegionMode.Polite }, align = TextAlign.Center,
        )
        if (quiet.more.isNotEmpty()) Label(quiet.more, inter(13f, 450, 1.4f), color = colors.muted, align = TextAlign.Center)
        if (quiet.canStart) {
            Button(start, Modifier.padding(top = 14.dp).widthIn(min = 200.dp).heightIn(min = 48.dp), ButtonKind.Primary, radius = 14.dp) {
                Label("Start it", inter(15f, 700))
            }
        }
    } }
}
