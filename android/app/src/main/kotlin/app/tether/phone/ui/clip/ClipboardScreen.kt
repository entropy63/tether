package app.tether.phone.ui.clip

import android.os.Build
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.tether.phone.R
import app.tether.phone.clip.ClipContent
import app.tether.phone.clip.ClipItem
import app.tether.phone.clip.ClipPage
import app.tether.phone.clip.ClipTab
import app.tether.phone.clip.Clipboard
import app.tether.phone.clip.Opening
import app.tether.phone.clip.SyncStatus
import app.tether.phone.clip.TRANSFER_FOLDER
import app.tether.phone.clip.transferred
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.ConfirmSheet
import app.tether.phone.ui.Dot
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.LocalBottomCover
import app.tether.phone.ui.BottomFade
import app.tether.phone.ui.HEADER_UNDER_TEXT
import app.tether.phone.ui.PAGE_TITLE
import app.tether.phone.ui.PageHeader
import app.tether.phone.ui.Sheet
import app.tether.phone.ui.StopWords
import app.tether.phone.ui.ThisDevice
import app.tether.phone.ui.headerChip
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** A page of the list, and what it was asked for. */
private class Loaded(val tab: ClipTab, val query: String, val page: ClipPage)

/** The list is usually there long before this. */
internal const val BUSY_MS = 150L

/** A short message at the bottom. Each one is new, even with the same words. */
private class Notice(val text: String)

private class Revealed(val id: String, val content: ClipContent)

@Composable
fun ClipboardScreen(
    clipboard: Clipboard,
    /** Private copies are dots until asked for. */
    dots: Boolean,
    check: PhoneCheck,
    turnSyncOn: () -> Unit,
    setup: SetupActions,
    modifier: Modifier = Modifier,
    /** The history lock is wanted but there is no screen lock. */
    unprotected: Boolean = false,
    /** Tether is stopped in the background: [turnSyncOn] then turns that on again. */
    stopped: Boolean = false,
    now: () -> Long = System::currentTimeMillis,
    decodeOn: CoroutineDispatcher = Dispatchers.Default,
) {
    val colors = LocalColors.current
    val scope = rememberCoroutineScope()
    val status by clipboard.status.collectAsStateWithLifecycle()
    val transfers by clipboard.transfers.collectAsStateWithLifecycle()
    val access by clipboard.access.collectAsStateWithLifecycle()

    var tab by rememberSaveable { mutableStateOf(ClipTab.History) }
    var query by rememberSaveable { mutableStateOf("") }
    var limit by remember(tab, query) { mutableIntStateOf(PAGE) }
    var loaded by remember { mutableStateOf<Loaded?>(null) }
    var selecting by remember { mutableStateOf(false) }
    var selection by remember { mutableStateOf(Selection()) }
    var notice by remember { mutableStateOf<Notice?>(null) }
    var revealed by remember { mutableStateOf<Revealed?>(null) }
    var saving by remember { mutableStateOf(emptySet<String>()) }
    var deleting by remember { mutableStateOf(false) }
    /** A transferred file that turned out to be gone. */
    var missing by remember { mutableStateOf<String?>(null) }
    /** ...or is in a folder that cannot be reached: its name. */
    var unreachable by remember { mutableStateOf<String?>(null) }
    val context = LocalContext.current
    var adding by rememberSaveable { mutableStateOf(false) }
    val list = rememberLazyListState()
    val thumbs = remember(clipboard) { Thumbs(clipboard, decodeOn) }
    val time by produceState(now()) {
        while (true) {
            delay(20_000)
            value = now()
        }
    }

    fun tell(text: String) {
        notice = Notice(text)
    }

    fun stopSelecting() {
        selecting = false
        selection = Selection()
    }

    LaunchedEffect(tab, query) { list.scrollToItem(0) }
    LaunchedEffect(tab, query, limit) {
        // Not an empty page while the history is busy with a long round of sync.
        val waiting = launch {
            delay(BUSY_MS)
            if (loaded?.tab != tab && query.isEmpty()) {
                clipboard.meanwhile(tab)?.let { loaded = Loaded(tab, query, it) }
            }
        }
        clipboard.revision.collect {
            val page = clipboard.list(tab, query, limit)
            waiting.cancel()
            // At the top, stay at the top: a new copy should be seen arriving.
            if (!list.canScrollBackward) list.requestScrollToItem(0)
            loaded = Loaded(tab, query, page)
            // Only the whole list can say that a ticked row is gone.
            if (query.isEmpty() && page.items.size >= page.total) {
                selection = selection.only(page.items.mapTo(HashSet()) { it.id })
            }
        }
    }
    val current = loaded?.takeIf { it.tab == tab }
    val items = current?.page?.items.orEmpty()
    val total = current?.page?.total ?: 0
    val nearEnd by remember(list) {
        derivedStateOf {
            val info = list.layoutInfo
            (info.visibleItemsInfo.lastOrNull()?.index ?: 0) >= info.totalItemsCount - 12
        }
    }
    LaunchedEffect(nearEnd, items.size) {
        if (nearEnd && items.size >= limit && items.size < total) limit += PAGE
    }

    LaunchedEffect(notice) {
        if (notice != null) {
            delay(2_500)
            notice = null
        }
    }
    LaunchedEffect(revealed) {
        if (revealed != null) {
            delay(SHOWN_FOR_MS)
            revealed = null
        }
    }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { revealed = null }
    BackHandler(selecting) { stopSelecting() }

    // From Android 13 the system says "copied" itself, and hides what is marked private;
    // a word of ours would be one confirmation too many. Before that nothing says it.
    fun copied(done: Boolean, said: String = "Copied") {
        if (!done) {
            tell("Could not copy")
        } else if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            Toast.makeText(context, said, Toast.LENGTH_SHORT).show()
        }
    }

    fun open(id: String, folder: Boolean = false) {
        val place = items.firstOrNull { it.id == id }?.folder ?: TRANSFER_FOLDER
        scope.launch {
            when (val result = clipboard.open(id, folder)) {
                Opening.Opened, Opening.Folder -> {}
                Opening.NoApp, Opening.Installer -> {
                    // Said while Tether is still in front: the folder comes over it.
                    val why = if (result == Opening.NoApp) {
                        "No app here opens it. It is in $place."
                    } else {
                        "Tap it in $place to install it."
                    }
                    Toast.makeText(context, why, Toast.LENGTH_LONG).show()
                    if (clipboard.open(id, folder = true) != Opening.Folder) tell(why)
                }
                Opening.Unreachable ->
                    if (canTransfer(status)) {
                        unreachable = place
                        missing = id
                    } else {
                        tell("$place cannot be reached now, so this file cannot be opened.")
                    }
                Opening.Missing ->
                    if (canTransfer(status)) {
                        unreachable = null
                        missing = id
                    } else {
                        tell("The file was moved or deleted. It can be transferred again with the PC there.")
                    }
                Opening.Failed -> tell(
                    if (folder) "No file manager opened. The file is in $place."
                    else "Could not show it. It is in $place.",
                )
            }
        }
    }

    fun tap(item: ClipItem) {
        if (selecting) {
            selection = selection.toggle(item)
        } else if (item.away) {
            tell(if (canTransfer(status)) "Still on the PC. Press Transfer first." else "Still on the PC.")
        } else if (item.transferred) {
            open(item.id)
        } else {
            scope.launch { copied(clipboard.copy(listOf(item.id))) }
        }
    }

    fun show(item: ClipItem) {
        fun reveal() {
            scope.launch {
                val content = clipboard.content(item.id)
                if (content == null) tell("Could not show it") else revealed = Revealed(item.id, content)
            }
        }
        // With no screen lock there is nothing to ask for.
        if (check.available) check.ask("Show password") { if (it == CheckResult.Passed) reveal() } else reveal()
    }

    // The row of actions floats above the bar, with the list running on beneath both.
    val cover = LocalBottomCover.current
    var rowPixels by remember { mutableIntStateOf(0) }
    val acting = selecting && selection.size > 0
    val row = if (acting) with(LocalDensity.current) { rowPixels.toDp() } else 0.dp

    Box(modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize().padding(start = 14.dp, end = 14.dp, top = 6.dp)) {
            Header(status)
            if (stopped) Banner("${StopWords.NOW}. Copies stay on this ${ThisDevice.word}.", StopWords.ON, turnSyncOn)
            else when (status) {
                SyncStatus.Off -> Banner("Sync is off. Copies stay on this ${ThisDevice.word}.", "Turn on", turnSyncOn)
                SyncStatus.NoLocalNetwork ->
                    Banner("Sync needs local network access. Allow it on the Home tab.")
                SyncStatus.OffOnPc -> Banner("\"Sync with phone\" is off on the PC.")
                SyncStatus.Mismatch -> Banner("Update Tether on the PC and the ${ThisDevice.word} to sync.")
                SyncStatus.Locked -> Banner("The history on this ${ThisDevice.word} cannot be opened.")
                else -> {}
            }
            Field(
                query, { query = it }, "Search",
                Modifier.fillMaxWidth(), icon = R.drawable.ic_search, imeAction = ImeAction.Search,
            )
            FlowRow(
                Modifier.fillMaxWidth().padding(top = 6.dp, bottom = 4.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                itemVerticalAlignment = Alignment.CenterVertically,
            ) {
                fun switchTo(to: ClipTab) {
                    if (to != tab) {
                        stopSelecting()
                        revealed = null
                        tab = to
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    TabPill("History", tab == ClipTab.History) { switchTo(ClipTab.History) }
                    TabPill("Saved", tab == ClipTab.Saved) { switchTo(ClipTab.Saved) }
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (tab == ClipTab.Saved && !selecting) {
                        TextTap("Add text", R.drawable.ic_plus) { adding = true }
                    }
                    if (selecting) {
                        TextTap("Done") { stopSelecting() }
                    } else if (items.isNotEmpty()) {
                        TextTap("Select") { selecting = true }
                    }
                }
            }
            LazyColumn(
                Modifier.weight(1f).fillMaxWidth(),
                state = list,
                contentPadding = PaddingValues(bottom = 20.dp + cover + row),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (unprotected) item(key = "unprotected") { Unprotected() }
                // Only there when something is missing, so that nothing leaves a gap.
                if (setupItems(access).isNotEmpty()) {
                    item(key = "setup") { SyncSetup(access, setup, folding = true) }
                }
                items(items, key = { it.id }) { item ->
                    ClipRow(
                        item = item,
                        tab = tab,
                        dots = dots,
                        revealed = revealed?.takeIf { it.id == item.id }?.content,
                        clipboard = clipboard,
                        thumbs = thumbs,
                        transfer = transfers[item.id],
                        canTransfer = canTransfer(status),
                        saving = item.id in saving,
                        selecting = selecting,
                        ticked = selection.has(item.id),
                        number = selection.number(item.id),
                        now = time,
                        actions = RowActions(
                            tap = { tap(item) },
                            hold = {
                                selecting = true
                                selection = selection.toggle(item)
                            },
                            show = { show(item) },
                            hide = { revealed = null },
                            save = {
                                saving = saving + item.id
                                scope.launch {
                                    val saved = clipboard.saveImage(item.id)
                                    saving = saving - item.id
                                    tell(if (saved) "Saved to Pictures/Tether" else "Could not save the picture")
                                }
                            },
                            transfer = { clipboard.transfer(item.id) },
                            cancel = { clipboard.cancelTransfer(item.id) },
                            folder = { open(item.id, folder = true) },
                        ),
                    )
                }
                if (current != null && items.isEmpty()) item(key = "empty") { Empty(tab, current.query) }
            }
        }

        BottomFade(row)

        if (acting) {
            SelectionBar(
                selection,
                Modifier
                    .align(Alignment.BottomCenter)
                    .padding(start = 14.dp, end = 14.dp, bottom = cover)
                    .onSizeChanged { rowPixels = it.height },
                delete = { deleting = true },
                keep = if (tab == ClipTab.History && selection.keepIds.isNotEmpty()) {
                    {
                        val ids = selection.keepIds
                        stopSelecting()
                        scope.launch {
                            ids.forEach { clipboard.pin(it) }
                            tell("Kept in Saved")
                        }
                    }
                } else {
                    null
                },
                folder = selection.folderId?.let { id ->
                    {
                        stopSelecting()
                        open(id, folder = true)
                    }
                },
                copy = {
                    val ids = selection.copyIds
                    stopSelecting()
                    scope.launch {
                        val done = clipboard.copy(ids)
                        copied(done, if (ids.size > 1) "Copied ${ids.size} texts together" else "Copied")
                    }
                },
            )
        }

        notice?.let { shown ->
            Row(
                Modifier
                    .align(Alignment.BottomCenter)
                    .padding(start = 16.dp, end = 16.dp, bottom = cover + if (acting) row + 8.dp else 16.dp)
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(14.dp))
                    .background(colors.text)
                    .padding(horizontal = 16.dp, vertical = 14.dp),
            ) { Label(shown.text, inter(14f, 600), color = colors.window) }
        }
    }

    if (deleting) {
        val count = selection.size
        ConfirmSheet(
            R.drawable.ic_trash,
            if (count == 1) "Delete this item?" else "Delete $count items?",
            if (tab == ClipTab.History) {
                "With sync on, this also deletes from the PC's history. Saved texts stay in Saved."
            } else {
                "With sync on, this also removes from Saved on the PC."
            },
            "Delete",
            onCancel = { deleting = false },
            onConfirm = {
                val ids = selection.ticks.map { it.id }
                val from = tab
                deleting = false
                stopSelecting()
                scope.launch { ids.forEach { clipboard.remove(it, from) } }
            },
        )
    }

    missing?.let { id ->
        ConfirmSheet(
            R.drawable.ic_file,
            if (unreachable == null) "This file was moved or deleted" else "This file's folder cannot be reached",
            if (unreachable == null) "It is no longer where Tether put it. Transfer it from the PC again?"
            else "It is in $unreachable. Transfer it from the PC again?",
            "Transfer again",
            onCancel = { missing = null },
            onConfirm = {
                missing = null
                clipboard.transfer(id)
            },
            danger = false,
        )
    }

    if (adding) {
        AddTextSheet(
            cancel = { adding = false },
            save = { title, text ->
                adding = false
                // A search would hide what was just added.
                query = ""
                scope.launch {
                    clipboard.addSaved(title, text)
                    tell("Added to Saved")
                }
            },
        )
    }
}

@Composable
private fun Header(status: SyncStatus) {
    val colors = LocalColors.current
    val chip = chip(status)
    PageHeader(under = HEADER_UNDER_TEXT) {
        Label("Clipboard", PAGE_TITLE, Modifier.weight(1f))
        Row(
            Modifier.headerChip(if (chip.tone == Tone.Warn) colors.warnFill else colors.card),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(7.dp),
        ) {
            val (dot, ink) = when (chip.tone) {
                Tone.Ok -> colors.ok to colors.muted
                Tone.Quiet -> colors.muted to colors.muted
                Tone.Warn -> colors.warn to colors.warn
                Tone.Danger -> colors.danger to colors.danger
            }
            Dot(dot)
            Label(chip.text, inter(12.5f, 650), color = ink)
        }
    }
}

@Composable
private fun Banner(text: String, action: String? = null, onClick: () -> Unit = {}) {
    val colors = LocalColors.current
    Row(
        Modifier
            .padding(bottom = 8.dp)
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(colors.warnFill)
            .defaultMinSize(minHeight = 48.dp)
            .padding(horizontal = 12.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Glyph(R.drawable.ic_sync_off, 20.dp, colors.warn)
        Label(text, inter(13f, 600), Modifier.weight(1f), colors.warn)
        if (action != null) SmallButton(action, onClick, fill = colors.card)
    }
}

@Composable
private fun TabPill(text: String, selected: Boolean, onClick: () -> Unit) {
    val colors = LocalColors.current
    Box(
        Modifier
            .defaultMinSize(minWidth = 40.dp, minHeight = 40.dp)
            .clip(CircleShape)
            .selectable(selected = selected, role = Role.Tab, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier
                .clip(CircleShape)
                .background(if (selected) colors.accent else Color.Transparent)
                .padding(horizontal = 14.dp, vertical = 6.dp),
        ) { Label(text, inter(13f, 600), color = if (selected) colors.onAccent else colors.muted) }
    }
}

@Composable
private fun TextTap(text: String, icon: Int? = null, onClick: () -> Unit) {
    val colors = LocalColors.current
    Row(
        Modifier
            .defaultMinSize(minWidth = 40.dp, minHeight = 40.dp)
            .clip(RoundedCornerShape(9.dp))
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(5.dp, Alignment.CenterHorizontally),
    ) {
        if (icon != null) Glyph(icon, 16.dp, colors.accent)
        Label(text, inter(13f, 700), color = colors.accent)
    }
}

@Composable
private fun SelectionBar(
    selection: Selection,
    modifier: Modifier,
    delete: () -> Unit,
    keep: (() -> Unit)?,
    folder: (() -> Unit)?,
    copy: () -> Unit,
) {
    val colors = LocalColors.current
    FlowRow(
        modifier.fillMaxWidth().padding(top = 2.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
        itemVerticalAlignment = Alignment.CenterVertically,
    ) {
        val padding = PaddingValues(horizontal = 14.dp, vertical = 12.dp)
        Button(delete, Modifier.heightIn(min = 48.dp), ButtonKind.Danger, radius = 12.dp, padding = padding) {
            Label("Delete", inter(13f, 700))
        }
        if (keep != null) {
            Button(keep, Modifier.heightIn(min = 48.dp), radius = 12.dp, padding = padding) {
                Label("Keep in Saved", inter(13f, 700))
            }
        }
        if (folder != null) {
            Button(folder, Modifier.heightIn(min = 48.dp), radius = 12.dp, padding = padding) {
                Label("Show in folder", inter(13f, 700))
            }
        }
        val label = selection.copyLabel
        if (label != null) {
            Button(copy, Modifier.weight(1f).widthIn(min = 150.dp).heightIn(min = 48.dp), ButtonKind.Primary, radius = 12.dp) {
                Label(label, inter(14.5f, 800), align = TextAlign.Center, lines = 2)
            }
        } else {
            Label(
                "Only texts can be copied together.",
                inter(12f, 450), Modifier.weight(1f), colors.muted,
            )
        }
    }
}

@Composable
private fun Unprotected() {
    val colors = LocalColors.current
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(colors.card)
            .padding(12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Glyph(R.drawable.ic_lock, 20.dp, colors.muted)
        Label(
            "This ${ThisDevice.word} has no screen lock, so the history is not locked.",
            inter(13f, 550), Modifier.weight(1f),
        )
    }
}

@Composable
private fun Empty(tab: ClipTab, query: String) {
    val colors = LocalColors.current
    val (title, text) = when {
        query.isNotEmpty() ->
            "No matches" to "Nothing in ${if (tab == ClipTab.History) "History" else "Saved"} matches your search."
        tab == ClipTab.History -> "Nothing here yet" to "What you copy shows up here."
        else -> "No saved texts" to "Add one, or press and hold a text in History and keep it in Saved."
    }
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 40.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Label(title, inter(16f, 700), align = TextAlign.Center)
        Label(text, inter(13f, 450, 1.4f), Modifier.padding(top = 6.dp), colors.muted, TextAlign.Center)
    }
}

/** A text typed in by the person, with a name if they like. */
@Composable
private fun AddTextSheet(cancel: () -> Unit, save: (title: String, text: String) -> Unit) {
    var title by rememberSaveable { mutableStateOf("") }
    var text by rememberSaveable { mutableStateOf("") }
    Sheet(onDismiss = cancel) {
        Column(Modifier.imePadding(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Label("Add a saved text", inter(20f, 700), Modifier.padding(bottom = 4.dp))
            Field(title, { title = it }, "Title (optional)", Modifier.fillMaxWidth(), imeAction = ImeAction.Next)
            Field(text, { text = it }, "Text", Modifier.fillMaxWidth(), singleLine = false, minLines = 3)
            Row(Modifier.padding(top = 6.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Button(cancel, Modifier.weight(1f).height(48.dp), radius = 14.dp) {
                    Label("Cancel", inter(15f, 700))
                }
                Button(
                    { save(title.trim(), text) },
                    Modifier.weight(1f).height(48.dp).alpha(if (text.isNotBlank()) 1f else 0.42f),
                    kind = ButtonKind.Primary,
                    enabled = text.isNotBlank(),
                    radius = 14.dp,
                ) { Label("Save", inter(15f, 700)) }
            }
        }
    }
}
