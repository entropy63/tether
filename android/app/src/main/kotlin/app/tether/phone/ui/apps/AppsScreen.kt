package app.tether.phone.ui.apps

import android.content.res.Configuration
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.tether.phone.R
import app.tether.phone.apps.AppsFeed
import app.tether.phone.apps.AppsUi
import app.tether.phone.apps.Said
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcApp
import app.tether.phone.link.Phase
import app.tether.phone.ui.BottomFade
import app.tether.phone.ui.Dot
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.LocalBottomCover
import app.tether.phone.ui.Sheet
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged

/** Opacity of anything that cannot be used now. */
private const val FADED = 0.42f

private val SIDES = 14.dp
private val ICON = 46.dp

class AppsActions(
    val back: () -> Unit = {},
    /** One in the grid was tapped. */
    val open: (PcApp) -> Unit = {},
    /** From the sheet, which names it. */
    val openNamed: (PcApp) -> Unit = open,
    val pin: (PcApp, Boolean) -> Unit = { _, _ -> },
    /** The apps whose icons are needed now, by id. */
    val want: (List<String>) -> Unit = {},
)

/** "Open an app". The PC is asked only while this is on the screen: leaving the app stops it as Back does. */
@Composable
fun AppsTab(link: LinkUi, newFeed: () -> AppsFeed, back: () -> Unit) {
    val feed = remember { newFeed() }
    val reach = when {
        link.phase == Phase.Online && link.state != null -> Reach.Online
        link.phase == Phase.Connecting || link.phase == Phase.Waking -> Reach.Connecting
        else -> Reach.Away
    }
    // A PC that took the right away while the app was in the background is not asked again.
    val may = reach == Reach.Online && link.state?.apps == true
    LifecycleStartEffect(feed, may) {
        feed.start(may)
        onStopOrDispose { feed.stop() }
    }
    val ui by feed.ui.collectAsStateWithLifecycle()
    AppsScreen(
        ui, link.pcName.ifBlank { "Your PC" }, reach,
        remember(feed, back) {
            AppsActions(
                back,
                open = { feed.open(it) },
                openNamed = { feed.open(it, named = true) },
                pin = { app, on -> feed.pin(app.id, on) },
                want = feed::want,
            )
        },
    )
}

@Composable
fun AppsScreen(ui: AppsUi, pcName: String, reach: Reach, actions: AppsActions, modifier: Modifier = Modifier) {
    val search = rememberTextFieldState()
    val query = search.text.toString()
    /** The app whose sheet is open. */
    var held by rememberSaveable { mutableStateOf<String?>(null) }
    BackHandler(query.isNotEmpty()) { search.clearText() }
    val back = { if (search.text.isNotEmpty()) search.clearText() else actions.back() }

    val apps = ui.apps.orEmpty()
    // Once for a list, and not for every letter that is typed.
    val names = remember(apps) { lazy(LazyThreadSafetyMode.NONE) { apps.map { plain(it.name) } } }
    val cells = remember(apps, ui.pins, query) { cells(apps, ui.pins, query, names) }
    val grid = rememberLazyGridState()
    KeepPlace(grid, cells, query)
    AskForIcons(grid, cells, actions.want)

    val cover = LocalBottomCover.current
    val online = reach == Reach.Online
    val message = message(ui, reach, pcName)
    Box(modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize().padding(top = 6.dp)) {
            // Lying down there is no height for two rows.
            if (LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE) {
                Row(Modifier.padding(start = 8.dp, end = SIDES), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                    Header(pcName, online, back, Modifier.weight(1f))
                    Search(search, "Search apps on $pcName", Modifier.weight(1f))
                }
            } else {
                Header(pcName, online, back, Modifier.padding(start = 8.dp, end = SIDES + 4.dp))
                Search(search, "Search apps on $pcName", Modifier.padding(horizontal = SIDES))
            }
            val nothing = noAppsText(ui, reach, pcName)
            if (nothing != null) {
                NoApps(nothing)
            } else {
                // A name of ten letters or so stays whole.
                val narrowest = maxOf(76f, 60f * LocalDensity.current.fontScale).dp
                LazyVerticalGrid(
                    GridCells.Adaptive(narrowest),
                    Modifier.weight(1f).fillMaxWidth().alpha(if (online) 1f else FADED).testTag("apps"),
                    grid,
                    PaddingValues(start = SIDES, end = SIDES, top = 10.dp, bottom = 20.dp + cover),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    items(
                        cells.size,
                        key = { cells[it].key },
                        span = { GridItemSpan(if (cells[it] is Cell.Heading) maxLineSpan else 1) },
                        contentType = { cells[it] is Cell.Heading },
                    ) { at ->
                        when (val cell = cells[at]) {
                            is Cell.Heading -> Heading(cell.text, told = cell.key == "found")
                            is Cell.App -> AppTile(
                                cell.app, ui.icons[cell.app.id]?.picture, pcName, online, actions.open,
                            ) { held = it.id }
                        }
                    }
                }
            }
        }
        BottomFade(if (message != null) 58.dp else 0.dp)
        if (message != null) Message(message)
    }

    held?.let { id ->
        val app = apps.firstOrNull { it.id == id }
        if (app == null) {
            LaunchedEffect(Unit) { held = null }
        } else {
            Sheet(onDismiss = { held = null }) {
                AppContent(
                    app, ui.icons[id]?.picture, pcName, online, pinned = id in ui.pins,
                    open = {
                        held = null
                        actions.openNamed(app)
                    },
                    pin = {
                        held = null
                        actions.pin(app, it)
                    },
                )
            }
        }
    }
}

/**
 * A new list, a pin or an icon does not move what the person looks at. Only at the very top
 * the page stays at the top, and a search begins there.
 */
@Composable
private fun KeepPlace(grid: LazyGridState, cells: List<Cell>, query: String) {
    val last = remember { arrayOf(cells, query) }
    // After the change and before it is laid out: `canScrollBackward` is still of what was there.
    SideEffect {
        val other = last[1] != query
        if (last[0] !== cells && (other || !grid.canScrollBackward)) grid.requestScrollToItem(0)
        last[0] = cells
        last[1] = query
    }
}

@Composable
private fun AskForIcons(grid: LazyGridState, cells: List<Cell>, want: (List<String>) -> Unit) {
    val now by rememberUpdatedState(cells)
    val ask by rememberUpdatedState(want)
    LaunchedEffect(grid) {
        snapshotFlow {
            val seen = grid.layoutInfo.visibleItemsInfo
            if (seen.isEmpty()) null else Triple(now, seen.first().index, seen.last().index)
        }
            // The layout is new with every bit of a scroll, and the rows on the screen are not.
            .distinctUntilChanged()
            .collect { seen -> ask(if (seen == null) emptyList() else soonSeen(seen.first, seen.second, seen.third)) }
    }
}

@Composable
private fun Header(pcName: String, online: Boolean, back: () -> Unit, modifier: Modifier) {
    val colors = LocalColors.current
    TextUpTo {
        Row(
            modifier.fillMaxWidth().heightIn(min = 58.dp).padding(top = 3.dp, bottom = 7.dp),
            Arrangement.spacedBy(6.dp),
            Alignment.CenterVertically,
        ) {
            Box(
                Modifier.size(48.dp).clip(RoundedCornerShape(14.dp)).clickable(role = Role.Button, onClick = back),
                Alignment.Center,
            ) { Glyph(R.drawable.ic_back, 24.dp, description = "Back") }
            Label("Open an app", inter(22f, 750), Modifier.semantics { heading() }, lines = 1)
            // The title is whole, and the PC's name gives way. On a narrow phone only its dot stays.
            BoxWithConstraints(Modifier.weight(1f), Alignment.CenterEnd) {
                val named = maxWidth >= 76.dp
                Row(
                    Modifier
                        .clip(CircleShape)
                        .background(colors.card)
                        .padding(horizontal = 12.dp, vertical = 7.dp)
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

@Composable
private fun Search(search: TextFieldState, hint: String, modifier: Modifier) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(14.dp)
    val touches = remember { MutableInteractionSource() }
    val focused by touches.collectIsFocusedAsState()
    val keyboard = LocalSoftwareKeyboardController.current
    val empty = search.text.isEmpty()
    BasicTextField(
        state = search,
        modifier = modifier.fillMaxWidth().testTag("search")
            // Only while it is empty: after that it would be read in place of what was typed.
            .semantics { if (empty) contentDescription = hint },
        textStyle = inter(14f, 550).copy(color = colors.text),
        cursorBrush = SolidColor(colors.accent),
        lineLimits = TextFieldLineLimits.SingleLine,
        interactionSource = touches,
        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Search),
        onKeyboardAction = { keyboard?.hide() },
        decorator = { input ->
            Row(
                Modifier
                    .heightIn(min = 50.dp)
                    .clip(shape)
                    .background(colors.card)
                    .border(if (focused) 1.5.dp else 1.dp, if (focused) colors.accent else colors.line, shape)
                    .padding(start = 15.dp, end = if (empty) 15.dp else 0.dp),
                Arrangement.spacedBy(12.dp),
                Alignment.CenterVertically,
            ) {
                Glyph(R.drawable.ic_search, 20.dp, colors.muted)
                Box(Modifier.weight(1f).padding(vertical = 12.dp)) {
                    if (empty) {
                        Label(hint, inter(14f, 500), Modifier.clearAndSetSemantics {}, colors.muted, lines = 1)
                    }
                    input()
                }
                if (!empty) {
                    Box(
                        Modifier.size(48.dp).clip(shape).clickable(role = Role.Button) { search.clearText() },
                        Alignment.Center,
                    ) { Glyph(R.drawable.ic_close, 18.dp, description = "Clear") }
                }
            }
        },
    )
}

@Composable
private fun Heading(text: String, told: Boolean) {
    Label(
        text, inter(12.5f, 650),
        Modifier.padding(start = 4.dp, end = 4.dp, top = 6.dp).semantics {
            heading()
            // How many were found is heard while typing.
            if (told) liveRegion = LiveRegionMode.Polite
        },
        LocalColors.current.muted,
    )
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun AppTile(
    app: PcApp,
    picture: ImageBitmap?,
    pcName: String,
    enabled: Boolean,
    open: (PcApp) -> Unit,
    hold: (PcApp) -> Unit,
) {
    Column(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 88.dp)
            .clip(RoundedCornerShape(14.dp))
            .combinedClickable(
                enabled = enabled,
                role = Role.Button,
                onLongClickLabel = "Open or pin",
                onLongClick = { hold(app) },
                onClick = { open(app) },
            )
            .semantics { contentDescription = "${app.name}, opens on $pcName" }
            .padding(horizontal = 2.dp, vertical = 8.dp),
        Arrangement.spacedBy(7.dp),
        Alignment.CenterHorizontally,
    ) {
        AppPicture(app, picture)
        Label(
            app.name, inter(11.5f, 550, 1.2f), Modifier.clearAndSetSemantics {},
            align = TextAlign.Center, lines = 2,
        )
    }
}

/** The app's own icon, or its first letter until that is here. */
@Composable
private fun AppPicture(app: PcApp, picture: ImageBitmap?) {
    if (picture != null) {
        Image(picture, contentDescription = null, Modifier.size(ICON))
        return
    }
    val colors = LocalColors.current
    Box(
        Modifier.size(ICON).clip(RoundedCornerShape(12.dp)).background(colors.raise).clearAndSetSemantics {},
        Alignment.Center,
    ) {
        val letter = remember(app.name) { String(Character.toChars(app.name.codePointAt(0))).uppercase() }
        // It has the room of the icon and no more.
        TextUpTo(1f) { Label(letter, inter(19f, 700), color = colors.muted, lines = 1) }
    }
}

@Composable
private fun ColumnScope.NoApps(text: String) {
    Box(
        Modifier
            .weight(1f)
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(start = 34.dp, end = 34.dp, top = 56.dp, bottom = 20.dp + LocalBottomCover.current),
        Alignment.TopCenter,
    ) {
        Label(
            text, inter(14f, 500, 1.45f), Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            LocalColors.current.muted, TextAlign.Center,
        )
    }
}

private class Note(val text: String, val icon: Int?, val fill: Color, val ink: Color)

/** What came of the last tap, and otherwise why nothing can be tapped. */
@Composable
private fun message(ui: AppsUi, reach: Reach, pcName: String): Note? {
    val colors = LocalColors.current
    ui.said?.words?.let {
        val text = saidText(it, pcName)
        return when (it) {
            is Said.Opening -> Note(text, R.drawable.ic_check, colors.selected, colors.onSelected)
            Said.Locked -> Note(text, R.drawable.ic_lock, colors.warnFill, colors.warn)
            else -> Note(text, null, colors.warnFill, colors.warn)
        }
    }
    // Coming back to the app connects in a moment, and a question may be lost once. Neither is worth a word.
    var slow by remember(reach, ui.lost) { mutableStateOf(false) }
    LaunchedEffect(reach, ui.lost) {
        delay(if (reach == Reach.Connecting) 1_000 else 2_000)
        slow = true
    }
    if (ui.apps.isNullOrEmpty() || reach != Reach.Away && !slow) return null
    return oldListText(reach, ui.lost, pcName)?.let { Note(it, null, colors.raise, colors.text) }
}

@Composable
private fun BoxScope.Message(note: Note) {
    Row(
        Modifier
            .align(Alignment.BottomCenter)
            .padding(start = SIDES, end = SIDES, bottom = 8.dp + LocalBottomCover.current)
            .fillMaxWidth()
            .heightIn(min = 50.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(note.fill)
            // A tap on it is not one for the app under it.
            .pointerInput(Unit) {}
            .padding(horizontal = 14.dp, vertical = 8.dp)
            .testTag("message"),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        if (note.icon != null) Glyph(note.icon, 20.dp, note.ink)
        Label(
            note.text, inter(13.5f, 600, 1.35f), Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            note.ink,
        )
    }
}

/** What holding an app offers. */
@Composable
fun ColumnScope.AppContent(
    app: PcApp,
    picture: ImageBitmap?,
    pcName: String,
    online: Boolean,
    pinned: Boolean,
    open: () -> Unit,
    pin: (Boolean) -> Unit,
) {
    Row(
        Modifier.padding(bottom = 12.dp),
        Arrangement.spacedBy(14.dp),
        Alignment.CenterVertically,
    ) {
        AppPicture(app, picture)
        Label(app.name, inter(20f, 700, 1.25f), Modifier.semantics { heading() })
    }
    Act(R.drawable.ic_open, "Open on $pcName", enabled = online, onClick = open)
    Box(Modifier.fillMaxWidth().height(1.dp).background(LocalColors.current.line))
    if (pinned) {
        Act(R.drawable.ic_unpin, "Unpin") { pin(false) }
    } else {
        Act(R.drawable.ic_pin, "Pin to the top", "Pinned apps come first in this window.") { pin(true) }
    }
}

@Composable
private fun Act(icon: Int, text: String, more: String? = null, enabled: Boolean = true, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .alpha(if (enabled) 1f else FADED)
            .clip(RoundedCornerShape(12.dp))
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .heightIn(min = 58.dp)
            .padding(horizontal = 4.dp, vertical = 6.dp),
        Arrangement.spacedBy(14.dp),
        Alignment.CenterVertically,
    ) {
        Glyph(icon, 22.dp)
        Column {
            Label(text, inter(14.5f, 650))
            if (more != null) {
                Label(more, inter(12f, 450, 1.35f), Modifier.padding(top = 2.dp), LocalColors.current.muted)
            }
        }
    }
}
