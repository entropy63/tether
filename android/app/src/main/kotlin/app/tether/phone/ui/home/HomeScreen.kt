package app.tether.phone.ui.home

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import app.tether.phone.R
import app.tether.phone.link.Command
import app.tether.phone.link.DownloadsCard
import app.tether.phone.link.Projection
import app.tether.phone.link.SongUi
import app.tether.phone.link.TimerAction
import app.tether.phone.link.TimerState
import app.tether.phone.ui.Button
import app.tether.phone.ui.BottomFade
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Choice
import app.tether.phone.ui.ConfirmSheet
import app.tether.phone.ui.HEADER_TOP
import app.tether.phone.ui.LocalPcInBar
import app.tether.phone.ui.LocalRoom
import app.tether.phone.ui.PAGE_TITLE
import app.tether.phone.ui.Sheet
import app.tether.phone.ui.StoppedLine
import app.tether.phone.ui.Dot
import app.tether.phone.ui.GiveWay
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.LocalBottomCover
import app.tether.phone.ui.SwitchKnob
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.ThisDevice
import app.tether.phone.ui.Tile
import app.tether.phone.ui.TileTitle
import app.tether.phone.ui.dashedBorder
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import java.text.DateFormat
import java.util.Date
import kotlinx.coroutines.delay
import kotlin.math.ceil

class HomeActions(
    val wake: () -> Unit = {},
    val run: (Command) -> Unit = {},
    val pairAgain: () -> Unit = {},
    val allowLocalNetwork: () -> Unit = {},
    /** The menu with each PC app's volume. */
    val mixer: () -> Unit = {},
    /** The page with the PC's apps. */
    val apps: () -> Unit = {},
    val gamepad: () -> Unit = {},
    /** The page with the PC's downloads. */
    val downloads: () -> Unit = {},
    /** "Edit Home". */
    val edit: () -> Unit = {},
    /** Tether was stopped in the background. */
    val turnOn: () -> Unit = {},
)

/** What opens over Home. */
internal enum class HomeSheet { TvMode, Outputs, Projection, Timer }

/** What the boxes do. On "Edit Home" they get an empty one of these: nothing there can reach the PC. */
internal class BoxActions(
    val run: (Command) -> Unit = {},
    /** For the power buttons, some of which ask first. */
    val ask: (Command) -> Unit = {},
    val wake: () -> Unit = {},
    val mixer: () -> Unit = {},
    val apps: () -> Unit = {},
    val gamepad: () -> Unit = {},
    val open: (HomeSheet) -> Unit = {},
    val downloads: () -> Unit = {},
)

/** What the timer needs to say how it goes. */
internal class HomeClock(val now: () -> Long, val wall: () -> Long)

/** By the window and not by the device: a phone on its side can be wide enough too. */
@Composable
internal fun homeColumns(): Int = if (LocalRoom.current.two) 2 else 1

@Composable
internal fun homeSight(ui: HomeUi): Sight = Sight(ui.boxes, large = LocalDensity.current.fontScale > 1.3f)

/** How far a title and the link beside it grow with the size of the text. */
private const val BESIDE = 1.15f

/** Between two boxes. */
internal val GAP = 10.dp

/** Opacity of anything that cannot be used now. */
internal const val FADED = 0.42f

@Composable
fun HomeScreen(
    ui: HomeUi,
    actions: HomeActions,
    modifier: Modifier = Modifier,
    /** The clock [HomeUi.stateAt] was taken from, in milliseconds. */
    clock: () -> Long = { 0 },
    /** Wall time, only to say when a timer was started. */
    wallTime: () -> Long = System::currentTimeMillis,
    phoneName: String = "",
    notice: String? = null,
    stopped: Boolean = false,
    scroll: ScrollState = rememberScrollState(),
    layouts: HomeLayouts = HomeLayouts(),
    /** What the PC plays, see [rememberPcSong]. */
    song: SongUi? = null,
    /** The PC's downloads in short, see [rememberDownloadsCard]. */
    downloads: DownloadsCard? = null,
    /** Right under the PC's name. */
    top: @Composable () -> Unit = {},
) {
    val colors = LocalColors.current
    // The command waiting for "are you sure".
    var asking by rememberSaveable { mutableStateOf<String?>(null) }
    var open by rememberSaveable { mutableStateOf<HomeSheet?>(null) }
    fun ask(command: Command) {
        if (confirmationFor(command, ui.pcName) == null) {
            actions.run(command)
        } else {
            asking = if (command == Command.ShutDown) "shut_down" else "restart"
        }
    }

    val cover = LocalBottomCover.current
    val inBar = LocalPcInBar.current
    Box(modifier.fillMaxSize()) {
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(scroll)
                .padding(start = 14.dp, end = 14.dp, top = 6.dp, bottom = 20.dp + cover),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            // At the side the bar has the name and the state in short: here is only what that leaves out.
            if (!inBar) Header(ui) else if (ui.status != ui.shortStatus) Status(ui, Modifier.padding(horizontal = 4.dp))
            // Never both: stopped, nothing of Tether runs here that could be told of.
            if (stopped) StoppedLine(actions.turnOn, Modifier.padding(horizontal = 4.dp)) else top()
            if (ui.offerPairAgain) {
                Notice("Pair again to keep using it.", "Pair again", actions.pairAgain)
            }
            if (ui.offerLocalNetwork) {
                Notice("Tether needs local network access to reach your PC.", "Allow", actions.allowLocalNetwork)
            }
            if (ui.offerAway) {
                Tile(Modifier.fillMaxWidth()) {
                    Label("To reach your PC from here, add its Tailscale address in Settings, under Away from home.", inter(14f, 550))
                }
            }
            val layout = layouts.of(homeColumns())
            val sight = homeSight(ui)
            val boxes = BoxActions(
                actions.run, ::ask, actions.wake, actions.mixer, actions.apps, actions.gamepad, open = { open = it },
                downloads = actions.downloads,
            )
            val times = HomeClock(clock, wallTime)
            if (layout.columns.indices.all { layout.rows(it, sight).isEmpty() }) {
                Notice("All boxes are removed.", "Edit Home", actions.edit)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(GAP)) {
                layout.columns.indices.forEach { column ->
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(GAP)) {
                        layout.rows(column, sight).forEach { row ->
                            key(row.boxes.first()) {
                                BoxRow(row, layout) { box, wide, its ->
                                    HomeBoxView(
                                        box, wide, row.whole, ui, song, boxes, phoneName, times,
                                        its.holding(actions.edit), downloads,
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }

        val headerGone = with(LocalDensity.current) { 50.dp.roundToPx() }
        val compact by remember { derivedStateOf { scroll.value > headerGone } }
        if (compact && !inBar) SmallHeader(ui)

        BottomFade()
        if (notice != null) {
            Row(
                Modifier
                    .align(Alignment.BottomCenter)
                    .padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 16.dp + cover)
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(14.dp))
                    .background(colors.text)
                    .padding(horizontal = 16.dp, vertical = 14.dp),
            ) {
                Label(
                    notice, inter(14f, 600), Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                    color = colors.window,
                )
            }
        }
    }

    if (open == HomeSheet.TvMode) {
        val tv = ui.tvOptions
        // Gone when the PC is: nothing could be saved.
        if (tv == null) {
            LaunchedEffect(Unit) { open = null }
        } else {
            Sheet(onDismiss = { open = null }) { TvContent(tv) { actions.run(Command.SetTvSettings(it)) } }
        }
    }

    if (open == HomeSheet.Outputs) {
        // As above: nothing could be chosen.
        if (!ui.enabled || ui.outputs.isEmpty()) {
            LaunchedEffect(Unit) { open = null }
        } else {
            Sheet(onDismiss = { open = null }) {
                OutputContent(ui.pcName, ui.outputs) {
                    open = null
                    actions.run(Command.SetOutput(it.id))
                }
            }
        }
    }

    if (open == HomeSheet.Projection) {
        if (!ui.enabled || !ui.projectionShown) {
            LaunchedEffect(Unit) { open = null }
        } else {
            Sheet(onDismiss = { open = null }) {
                Label("Projection", inter(20f, 700), Modifier.padding(bottom = 16.dp))
                ProjectionChoices(ui) {
                    open = null
                    actions.run(it)
                }
            }
        }
    }

    if (open == HomeSheet.Timer) {
        if (!ui.enabled) {
            LaunchedEffect(Unit) { open = null }
        } else {
            Sheet(onDismiss = { open = null }) {
                fun done(command: Command) {
                    open = null
                    actions.run(command)
                }
                val timer = ui.timer
                if (timer == null) {
                    Label("Timer", inter(20f, 700), Modifier.padding(bottom = 16.dp))
                    TimerChoices(enabled = true, ::done)
                } else {
                    TimerGoes(timer, ui.stateAt, HomeClock(clock, wallTime)) { done(Command.CancelTimer) }
                }
            }
        }
    }

    asking?.let { which ->
        val command = if (which == "shut_down") Command.ShutDown else Command.Restart
        val question = confirmationFor(command, ui.pcName) ?: return@let
        // The PC may have gone away while the question was open.
        if (!ui.enabled) {
            LaunchedEffect(which) { asking = null }
        } else {
            ConfirmSheet(
                question.icon, question.question, question.loss, question.action,
                onCancel = { asking = null },
                onConfirm = {
                    asking = null
                    actions.run(command)
                },
            )
        }
    }
}

/** One or two boxes beside each other. */
@Composable
private fun BoxRow(row: HomeRow, layout: HomeLayout, box: @Composable (HomeBox, Boolean, Modifier) -> Unit) {
    val one = row.boxes.first()
    if (layout.isWide(one)) {
        box(one, true, Modifier.fillMaxWidth())
        return
    }
    Row(Modifier.height(IntrinsicSize.Max), horizontalArrangement = Arrangement.spacedBy(GAP)) {
        row.boxes.forEach { key(it) { box(it, false, Modifier.weight(1f).fillMaxHeight()) } }
        // Alone it keeps its half.
        if (row.boxes.size == 1 && !row.whole) Spacer(Modifier.weight(1f))
    }
}

/** A box as it is on Home, in the size it has there. */
@Composable
internal fun HomeBoxView(
    box: HomeBox,
    wide: Boolean,
    /** It has the row to itself. */
    whole: Boolean,
    ui: HomeUi,
    song: SongUi?,
    actions: BoxActions,
    phoneName: String,
    clock: HomeClock,
    modifier: Modifier,
    downloads: DownloadsCard? = null,
) {
    val dim = modifier.alpha(if (ui.enabled) 1f else FADED)
    when (box) {
        // Its buttons fade one by one: Wake works without the PC.
        HomeBox.Power -> Power(ui, wide, actions.wake, actions.ask, modifier)
        HomeBox.Sound -> SoundBox(wide, ui, song, actions.run, actions.mixer, clock.now, dim)
        HomeBox.Output -> Outputs(ui, wide, actions.run, { actions.open(HomeSheet.Outputs) }, dim)
        HomeBox.Projection -> {
            if (wide) Projections(ui, actions.run, dim) else SmallProjection(ui, dim) { actions.open(HomeSheet.Projection) }
        }
        HomeBox.Lights -> ui.lights?.let { lights ->
            HalfSwitch("Lights", R.drawable.ic_bulb, 22.dp, lights, ui.enabled, highlight = false, dim) {
                actions.run(Command.SetLights(it))
            }
        }
        HomeBox.TvMode -> ui.tvMode?.let { tv ->
            HalfSwitch(
                "TV mode", R.drawable.ic_tv, 24.dp, tv, ui.enabled, highlight = tv.on == true, dim,
                options = ui.tvOptions?.let { { actions.open(HomeSheet.TvMode) } },
                warning = if (ui.tvOptions?.soundMissing == true) "Sound not found" else null,
            ) { actions.run(Command.SetTvMode(it)) }
        }
        HomeBox.PhoneSound -> ui.phoneSound?.let { sound ->
            fun pause(on: Boolean) = actions.run(Command.SetPhoneAudioPaused(on))
            if (wide) {
                PhoneSound(sound, ui.enabled, phoneName, dim, ::pause)
            } else {
                HalfSwitch(
                    "Pause ${ThisDevice.word} sound", R.drawable.ic_phone, 24.dp, sound, ui.enabled, highlight = false, dim,
                    short = "Pause sound", onChange = ::pause,
                )
            }
        }
        HomeBox.Timer -> {
            val timer = ui.timer
            when {
                !wide -> SmallTimer(ui, clock, modifier) { actions.open(HomeSheet.Timer) }
                timer != null -> TimerWaiting(timer, ui.stateAt, clock, modifier) { actions.run(Command.CancelTimer) }
                else -> TimerSetup(ui.enabled, dim, actions.run)
            }
        }
        HomeBox.Downloads -> DownloadsBox(downloads, wide, ui.enabled, dim, actions.downloads)
        HomeBox.Apps ->
            PageTile("Open an app", R.drawable.ic_apps, "open an app", ui.enabled, whole, dim, actions.apps)
        HomeBox.Gamepad ->
            PageTile("Gamepad", R.drawable.ic_gamepad, "gamepad tile", ui.enabled, whole, dim, actions.gamepad)
    }
}

@Composable
internal fun statusColor(dot: StatusDot): Color = when (dot) {
    StatusDot.Ok -> LocalColors.current.ok
    StatusDot.Warn -> LocalColors.current.warn
    StatusDot.Off -> LocalColors.current.muted
}

@Composable
private fun Header(ui: HomeUi) {
    Column(Modifier.fillMaxWidth().padding(start = 4.dp, end = 4.dp, top = HEADER_TOP, bottom = 2.dp)) {
        Label(ui.pcName, PAGE_TITLE, lines = 1)
        Status(ui, Modifier.padding(top = 2.dp))
    }
}

@Composable
private fun Status(ui: HomeUi, modifier: Modifier) {
    Row(modifier, verticalAlignment = Alignment.CenterVertically) {
        Dot(statusColor(ui.dot))
        Label(ui.status, inter(13f, 450), Modifier.padding(start = 6.dp).testTag("status"), LocalColors.current.muted)
    }
}

@Composable
private fun SmallHeader(ui: HomeUi) {
    val colors = LocalColors.current
    Row(
        Modifier
            .fillMaxWidth()
            .background(colors.window)
            .drawBehind { drawLine(colors.line, Offset(0f, size.height), Offset(size.width, size.height), 1.dp.toPx()) }
            .padding(horizontal = 18.dp, vertical = 9.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Label(ui.pcName, inter(17f, 700), Modifier.weight(1f), lines = 1)
        Dot(statusColor(ui.dot))
        Label(ui.shortStatus, inter(12.5f, 550), Modifier.padding(start = 6.dp), colors.muted)
    }
}

@Composable
private fun Notice(text: String, action: String, onClick: () -> Unit) {
    Tile(Modifier.fillMaxWidth()) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Label(text, inter(14f, 550), Modifier.weight(1f))
            Button(onClick, kind = ButtonKind.Primary) { Label(action, inter(13f, 700)) }
        }
    }
}

@Composable
private fun Power(ui: HomeUi, wide: Boolean, wake: () -> Unit, run: (Command) -> Unit, modifier: Modifier) {
    val colors = LocalColors.current
    @Composable
    fun RowScope.onPc(label: String, icon: Int, command: Command, ink: Color = colors.text) {
        PowerButton(label, icon, colors.raise, ink, ui.enabled, Modifier.weight(1f)) { run(command) }
    }
    @Composable
    fun RowScope.first() {
        val style = ui.wake
        // Two buttons and not one that changes: a finger that is down as the PC comes or
        // goes presses neither.
        if (style == null) {
            onPc("Shut down", R.drawable.ic_power, Command.ShutDown, colors.danger)
        } else {
            val solid = style == WakeStyle.Solid
            PowerButton(
                "Wake", R.drawable.ic_bolt,
                fill = if (solid) colors.accent else Color.Transparent,
                ink = if (solid) colors.onAccent else colors.muted,
                enabled = style != WakeStyle.Disabled,
                Modifier
                    .weight(1f)
                    .then(if (solid) Modifier else Modifier.dashedBorder(colors.line, 12.dp)),
                onClick = wake,
            )
        }
        onPc("Sleep", R.drawable.ic_sleep, Command.Sleep)
    }
    @Composable
    fun RowScope.rest() {
        onPc("Restart", R.drawable.ic_restart, Command.Restart)
        onPc("Lock", R.drawable.ic_lock, Command.Lock)
    }
    /** A PC that is away, or too old for it, has nothing to press here. */
    @Composable
    fun RowScope.screens() {
        val on = ui.black == true
        PowerButton(
            if (on) "Show screens" else "Black screens", if (on) R.drawable.ic_monitor else R.drawable.ic_monitor_off,
            fill = if (on) colors.accent else colors.raise,
            ink = if (on) colors.onAccent else colors.text,
            enabled = ui.black != null,
            Modifier.weight(1f).semantics {
                when {
                    on -> stateDescription = "The PC's screens are black"
                    ui.enabled && ui.black == null -> stateDescription = "Needs a newer Tether on the PC"
                }
            },
            low = !wide,
        ) { run(Command.SetBlack(!on)) }
    }
    /** All as high as the one with the most lines. */
    @Composable
    fun Together(buttons: @Composable RowScope.() -> Unit) =
        Row(Modifier.height(IntrinsicSize.Min), Arrangement.spacedBy(6.dp), content = buttons)
    Tile(modifier) {
        TileTitle("Power")
        if (wide) {
            Together {
                first()
                rest()
                screens()
            }
        } else {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Together { first() }
                Together { rest() }
                Together { screens() }
            }
        }
    }
}

@Composable
private fun PowerButton(
    label: String,
    icon: Int,
    fill: Color,
    ink: Color,
    enabled: Boolean,
    modifier: Modifier,
    /** For a row of its own: the words beside the picture. */
    low: Boolean = false,
    onClick: () -> Unit,
) {
    val button = modifier
        .fillMaxHeight()
        .alpha(if (enabled) 1f else FADED)
        .clip(RoundedCornerShape(12.dp))
        .background(fill)
        .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
    if (low) {
        Row(
            button.heightIn(min = 48.dp).padding(horizontal = 8.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        ) {
            Glyph(icon, 22.dp, ink)
            TextUpTo { Label(label, inter(10.5f, 600), color = ink, lines = 2) }
        }
        return
    }
    Column(
        button.padding(top = 12.dp, bottom = 10.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        Glyph(icon, 22.dp, ink)
        TextUpTo { Label(label, inter(10.5f, 600), color = ink, lines = 2, align = TextAlign.Center) }
    }
}

/** A tile's title, with a link to all the rest on its right while there is more. */
@Composable
internal fun LinkedTitle(
    title: String,
    link: String,
    more: Boolean,
    opens: String,
    tag: String,
    enabled: Boolean,
    open: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LocalColors.current
    val style = inter(12.5f, 650)
    // Held back beside the link the title is lower. Its row is not: a third output must not
    // change the height of the tile. The line grows with its letters, as Android does it.
    val line = style.lineHeight.value / style.fontSize.value
    val tall = with(LocalDensity.current) {
        if (fontScale > BESIDE) ceil(style.fontSize.toPx() * line).toDp() else 0.dp
    }
    Row(modifier.heightIn(min = tall), verticalAlignment = Alignment.CenterVertically) {
        TextUpTo(if (more) BESIDE else Float.MAX_VALUE) {
            Label(title, style, Modifier.weight(1f), colors.muted, lines = 1)
        }
        if (more) {
            Box(
                Modifier
                    .clip(RoundedCornerShape(8.dp))
                    .clickable(enabled = enabled, role = Role.Button, onClickLabel = opens, onClick = open)
                    .padding(horizontal = 6.dp)
                    .testTag(tag),
            ) { TextUpTo(BESIDE) { Label(link, inter(12.5f, 700), color = colors.accent, lines = 1) } }
        }
    }
}

@Composable
private fun Outputs(ui: HomeUi, wide: Boolean, run: (Command) -> Unit, all: () -> Unit, modifier: Modifier) {
    Tile(modifier.testTag("outputs")) {
        LinkedTitle(
            "Output", "All ›", ui.outputs.size > ui.outputRows.size, "All sound outputs", "all outputs", ui.enabled, all,
            Modifier.padding(bottom = 10.dp),
        )
        @Composable
        fun each(its: Modifier) = ui.outputRows.forEach { output ->
            key(output.id) {
                Box(its, propagateMinConstraints = true) { OutputChoice(output, ui.enabled, whole = false) { run(Command.SetOutput(output.id)) } }
            }
        }
        if (wide) {
            Row(Modifier.height(IntrinsicSize.Max), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                each(Modifier.weight(1f).fillMaxHeight())
            }
        } else {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) { each(Modifier) }
        }
    }
}

internal val projections = listOf(
    Triple(Projection.PcOnly, "PC screen only", R.drawable.ic_monitor),
    Triple(Projection.Duplicate, "Duplicate", R.drawable.ic_duplicate),
    Triple(Projection.Extend, "Extend", R.drawable.ic_extend),
    Triple(Projection.SecondOnly, "Second screen only", R.drawable.ic_second),
)

@Composable
private fun Projections(ui: HomeUi, run: (Command) -> Unit, modifier: Modifier) {
    Tile(modifier) {
        TileTitle("Projection")
        ProjectionChoices(ui, run)
    }
}

@Composable
private fun ProjectionChoices(ui: HomeUi, run: (Command) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        projections.chunked(2).forEach { pair ->
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                pair.forEach { (mode, label, icon) ->
                    Choice(
                        selected = ui.projection == mode,
                        onClick = { run(Command.SetProjection(mode)) },
                        enabled = ui.enabled,
                        modifier = Modifier.weight(1f),
                        padding = PaddingValues(horizontal = 4.dp, vertical = 10.dp),
                    ) {
                        Column(
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(5.dp),
                        ) {
                            Glyph(icon, 22.dp)
                            Label(label, inter(11.5f, 600), align = TextAlign.Center)
                        }
                    }
                }
            }
        }
    }
}

/** A box that is one switch, on half a row. */
@Composable
private fun HalfSwitch(
    title: String,
    icon: Int,
    iconSize: Dp,
    switch: Switch,
    enabled: Boolean,
    highlight: Boolean,
    modifier: Modifier,
    /** Opens what the switch can be set to do; `null` shows no link. */
    options: (() -> Unit)? = null,
    warning: String? = null,
    /** What stands there where [title] is too long; a screen reader says all of it. */
    short: String = title,
    onChange: (Boolean) -> Unit,
) {
    val colors = LocalColors.current
    Tile(modifier, selected = highlight, padding = PaddingValues(0.dp)) {
        GiveWay(
            10.dp,
            Modifier
                .toggleable(
                    value = switch.on == true,
                    enabled = enabled && switch.on != null,
                    role = Role.Switch,
                    onValueChange = onChange,
                )
                .testTag(title)
                .padding(14.dp),
            start = { Glyph(icon, iconSize) },
            end = { SwitchKnob(switch.on == true) },
        ) {
            Column {
                TextUpTo {
                    Label(
                        short, inter(12.5f, 650),
                        if (short == title) Modifier else Modifier.semantics { contentDescription = title },
                        color = if (highlight) colors.onSelected else colors.muted, lines = 2,
                    )
                }
                Label(
                    when (switch.on) {
                        true -> "On"
                        false -> "Off"
                        null -> "—"
                    },
                    inter(15f, 700), Modifier.padding(top = 3.dp),
                )
            }
        }
        if (warning != null) Label(warning, inter(12f, 600), Modifier.padding(start = 14.dp), colors.warn)
        if (options != null) {
            Box(
                Modifier
                    .padding(start = 8.dp, bottom = 6.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .clickable(role = Role.Button, onClickLabel = "$title options", onClick = options)
                    .padding(horizontal = 6.dp, vertical = 6.dp)
                    .testTag("$title options"),
            ) { TextUpTo { Label("Options ›", inter(12.5f, 700), color = colors.accent) } }
        }
    }
}

@Composable
private fun PhoneSound(
    switch: Switch,
    enabled: Boolean,
    phoneName: String,
    modifier: Modifier,
    onChange: (Boolean) -> Unit,
) {
    val colors = LocalColors.current
    Tile(modifier, padding = PaddingValues(0.dp)) {
        GiveWay(
            12.dp,
            Modifier
                .toggleable(
                    value = switch.on == true,
                    enabled = enabled && switch.on != null,
                    role = Role.Switch,
                    onValueChange = onChange,
                )
                .padding(14.dp),
            start = { Glyph(R.drawable.ic_phone, 24.dp) },
            end = { SwitchKnob(switch.on == true) },
        ) {
            Column {
                Label("Pause ${ThisDevice.word} sound", inter(14f, 650))
                val how = when (switch.on) {
                    true -> "Paused on the PC"
                    false -> "Playing through the PC"
                    null -> "—"
                }
                val named = if (switch.on == false && phoneName.isNotBlank()) "$how · $phoneName" else how
                Label(named, inter(12f, 450), Modifier.padding(top = 2.dp), colors.muted)
            }
        }
    }
}

/** What opens a page of its own. With the row to itself ([alone]) it says that it leads somewhere. */
@Composable
private fun PageTile(
    name: String, icon: Int, tag: String, enabled: Boolean, alone: Boolean, modifier: Modifier, open: () -> Unit,
) {
    Tile(modifier, padding = PaddingValues(0.dp)) {
        GiveWay(
            12.dp,
            Modifier
                .clickable(enabled = enabled, role = Role.Button, onClick = open)
                .then(if (alone) Modifier else Modifier.weight(1f))
                .heightIn(min = 60.dp)
                .testTag(tag)
                .padding(14.dp),
            start = { Glyph(icon, 24.dp) },
            end = if (alone) ({ Glyph(R.drawable.ic_chevron, 20.dp) }) else null,
        ) { Label(name, inter(14f, 650)) }
    }
}

@Composable
private fun TimerSetup(enabled: Boolean, modifier: Modifier, run: (Command) -> Unit) {
    Tile(modifier) {
        TileTitle("Timer")
        TimerChoices(enabled, run)
    }
}

@Composable
private fun TimerChoices(enabled: Boolean, run: (Command) -> Unit) {
    val colors = LocalColors.current
    var minutes by rememberSaveable { mutableIntStateOf(60) }
    var custom by rememberSaveable { mutableStateOf(false) }
    var shutDown by rememberSaveable { mutableStateOf(false) }
    var choosing by rememberSaveable { mutableStateOf(false) }

    Column {
        Row(Modifier.padding(bottom = 8.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            listOf(30 to "30 min", 60 to "1 hour", 120 to "2 hours").forEach { (length, label) ->
                Choice(
                    selected = !custom && minutes == length,
                    onClick = {
                        minutes = length
                        custom = false
                    },
                    enabled = enabled,
                    modifier = Modifier.weight(1f),
                ) { TextUpTo { Label(label, inter(11.5f, 600), lines = 2, align = TextAlign.Center) } }
            }
            Choice(
                selected = custom,
                onClick = { choosing = true },
                enabled = enabled,
                modifier = Modifier.weight(1f),
            ) {
                TextUpTo {
                    Label(
                        if (custom) durationText(minutes * 60L) else "Custom", inter(11.5f, 600),
                        lines = 2, align = TextAlign.Center,
                    )
                }
            }
        }
        Row(Modifier.padding(bottom = 10.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            @Composable
            fun then(forShutDown: Boolean, label: String, icon: Int) {
                Choice(
                    selected = shutDown == forShutDown,
                    onClick = { shutDown = forShutDown },
                    enabled = enabled,
                    modifier = Modifier.weight(1f).testTag("then $label"),
                    padding = PaddingValues(horizontal = 10.dp, vertical = 8.dp),
                ) {
                    val ink = if (forShutDown) colors.danger else LocalContentColor.current
                    CompositionLocalProvider(LocalContentColor provides ink) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(9.dp),
                        ) {
                            Glyph(icon, 18.dp)
                            Label(label, inter(13f, 600))
                        }
                    }
                }
            }
            then(false, "Sleep", R.drawable.ic_sleep)
            then(true, "Shut down", R.drawable.ic_power)
        }
        Button(
            onClick = {
                run(Command.StartTimer(minutes, if (shutDown) TimerAction.ShutDown else TimerAction.Sleep))
            },
            enabled = enabled,
            kind = ButtonKind.Primary,
            radius = 16.dp,
            modifier = Modifier.fillMaxWidth().height(48.dp),
        ) {
            Glyph(R.drawable.ic_clock, 20.dp)
            Label("Start timer", inter(15f, 800))
        }
    }

    if (choosing) {
        CustomTimerSheet(
            start = minutes,
            onCancel = { choosing = false },
            onChoose = {
                minutes = it
                custom = true
                choosing = false
            },
        )
    }
}

@Composable
private fun TimerWaiting(timer: TimerState, readAt: Long, clock: HomeClock, modifier: Modifier, cancel: () -> Unit) {
    Tile(modifier.testTag("timer"), selected = true) { TimerGoes(timer, readAt, clock, cancel) }
}

/** The seconds that are left, counted here between two reads. */
@Composable
internal fun secondsLeft(timer: TimerState, readAt: Long, clock: HomeClock): Long {
    var now by remember { mutableLongStateOf(clock.now()) }
    LaunchedEffect(timer, readAt) {
        while (true) {
            now = clock.now()
            delay(500)
        }
    }
    return remainingSeconds(timer, readAt, now)
}

@Composable
private fun TimerGoes(timer: TimerState, readAt: Long, clock: HomeClock, cancel: () -> Unit) {
    val colors = LocalColors.current
    val left = secondsLeft(timer, readAt, clock)
    // Fixed when the timer is first seen, so it does not wobble from read to read.
    val startedAt = remember(timer.totalSecs, timer.then) {
        clock.wall() - (timer.totalSecs - timer.remainingSecs) * 1000
    }
    Column {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Glyph(R.drawable.ic_clock, 24.dp)
            Column(Modifier.weight(1f)) {
                Label(if (timer.then == TimerAction.Sleep) "Sleeping in" else "Shutting down in", inter(14f, 650))
                val at = DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(startedAt))
                Label(
                    "Started at $at · ${durationText(timer.totalSecs)}",
                    inter(12f, 450), Modifier.padding(top = 2.dp), colors.muted,
                )
            }
            Button(cancel) { Label("Cancel", inter(13f, 700)) }
        }
        Label(
            countdownText(left), inter(40f, 800, spacing = (-0.02).em),
            Modifier.padding(top = 12.dp, bottom = 10.dp),
        )
        val done = if (timer.totalSecs > 0) 1f - left.toFloat() / timer.totalSecs else 0f
        Box(Modifier.fillMaxWidth().height(8.dp).clip(CircleShape).background(colors.raise)) {
            Box(
                Modifier
                    .fillMaxWidth(done.coerceIn(0.03f, 1f))
                    .fillMaxHeight()
                    .clip(CircleShape)
                    .background(colors.accent),
            )
        }
    }
}
