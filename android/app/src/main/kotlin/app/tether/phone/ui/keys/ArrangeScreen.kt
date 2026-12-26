package app.tether.phone.ui.keys

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitVerticalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.gestures.verticalDrag
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.absolutePadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.testTag
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.offset
import app.tether.phone.R
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.dashedBorder
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlin.math.roundToInt

/** Between two rows, in dp. */
private const val GAP = 10f

/** How far the bar to resize with reaches under the touch area, in dp. */
private const val BAR_BELOW = 13f

/** "Bigger" and "Smaller", in dp. */
private const val STEP = 20

/** A grip this near an edge has the list go on by itself, this fast. In dp, and dp a second. */
private const val EDGE = 40f
private const val SPEED = 480f

/** A handle and the room it has beside the rows. */
private val SIDE = 48.dp

private val DraftSaver = listSaver<PadLayout, String>({ it.encode() }, { PadLayout.decode(it) })

/** What the rows show here: every button there is, and none of them does anything. */
private val Shown = KeysUi("", enabled = false, modifiers = true)

/**
 * The draft and what a finger does to it. All in dp but for what is said to be pixels.
 * What changes with each move of a finger is read only where the rows are laid out.
 */
@Stable
private class Arranging(
    draft: MutableState<PadLayout>,
    private val scroll: ScrollState,
    private val density: Float,
    /** What the rows have on "Keys & mouse" with the phone upright. */
    private val room: Float,
) {
    var draft by draft
        private set
    val hidden by derivedStateOf { this.draft.hidden }
    val strip by derivedStateOf { this.draft.strip }

    /** As high as "Keys & mouse" draws it, however high it was saved. */
    val padHeight get() = minOf(draft.padHeight ?: PadLayout.DEFAULT_HEIGHT, draft.most(room))

    fun height(row: PadRow) = if (row == PadRow.Pad) padHeight + BAR_BELOW else row.height

    /** The row a finger has lifted. */
    var lifted by mutableStateOf<PadRow?>(null)
        private set
    private var resizing by mutableStateOf(false)
    val held get() = lifted != null || resizing

    /** How far the finger is from where it began, and where the list was then, in pixels. */
    private var finger by mutableFloatStateOf(0f)
    private var from = 0

    /** How far the lifted row is from its place: the list may have gone on under it. */
    private val by get() = finger + (scroll.value - from) / density

    /** The order there would be if the finger let go now. */
    val order by derivedStateOf {
        val row = lifted
        if (row == null) this.draft.order else landed(row).order
    }

    private fun landed(row: PadRow) =
        draft.moved(row, landing(draft.order, row, by, GAP, ::height) - draft.order.indexOf(row))

    fun top(row: PadRow, of: List<PadRow>) =
        of.takeWhile { it != row }.fold(0f) { sum, each -> sum + height(each) + GAP }

    /** Where the lifted row is. */
    fun liftedTop(row: PadRow) = top(row, draft.order) + by

    /** The row that was let go last, where that was, and how much of the way to its place is left. */
    var fallen by mutableStateOf<Pair<PadRow, Float>?>(null)
        private set
    private var left by mutableFloatStateOf(0f)

    suspend fun fall() {
        if (fallen == null) return
        animate(1f, 0f) { value, _ -> left = value }
        fallen = null
    }

    fun placed(row: PadRow, rest: Float): Float {
        if (row == lifted) return liftedTop(row)
        val at = fallen?.takeIf { it.first == row }?.second ?: return rest
        return rest + (at - rest) * left
    }

    /** What stands above the rows in the list, in pixels. */
    var above by mutableIntStateOf(0)

    /** Which way the list has to go on: -1, 0 or 1. */
    val pull by derivedStateOf {
        val row = lifted ?: return@derivedStateOf 0
        val middle = (height(row) - if (row == PadRow.Pad) BAR_BELOW else 0f) / 2
        val grip = liftedTop(row) + middle + (above - scroll.value) / density
        when {
            finger < 0 && grip < EDGE -> -1
            finger > 0 && grip > scroll.viewportSize / density - EDGE -> 1
            else -> 0
        }
    }

    suspend fun goOn() {
        if (pull == 0) return
        var last = withFrameNanos { it }
        do {
            val now = withFrameNanos { it }
            val went = scroll.scrollBy(pull * SPEED * density * (now - last) / 1e9f)
            last = now
        } while (went != 0f)
    }

    /** One finger at a time: false for another one. */
    fun lift(row: PadRow): Boolean {
        if (held) return false
        finger = 0f
        from = scroll.value
        fallen = null
        lifted = row
        return true
    }

    fun drag(by: Float) {
        finger += by
    }

    fun drop() {
        val row = lifted ?: return
        fallen = row to liftedTop(row)
        left = 1f
        draft = landed(row)
        lifted = null
    }

    private var wanted = 0f

    fun startResizing(): Boolean {
        if (held) return false
        wanted = padHeight.toFloat()
        resizing = true
        return true
    }

    fun pullBar(by: Float) {
        wanted += by
        resize(wanted.roundToInt())
    }

    fun stopResizing() {
        resizing = false
    }

    fun resize(to: Int) {
        val height = to.coerceIn(PadLayout.LEAST_HEIGHT, draft.most(room))
        // Already as high as it can be: what was saved for more room is kept.
        if (height != padHeight) draft = draft.copy(padHeight = height)
    }

    fun move(row: PadRow, by: Int) {
        if (!held) draft = draft.moved(row, by)
    }

    fun hide(row: PadRow, hide: Boolean) {
        draft = draft.copy(hidden = if (hide) draft.hidden + row else draft.hidden - row)
    }

    fun strip(to: Strip) {
        draft = draft.copy(strip = to)
    }

    fun putBack() {
        if (!held) draft = PadLayout()
    }
}

/** The rows of "Keys & mouse" to be moved, resized and hidden. Nothing here reaches the PC. */
@Composable
fun ArrangeScreen(
    saved: PadLayout,
    /** What the rows have on "Keys & mouse" with the phone upright, in dp. */
    room: Float,
    done: (PadLayout) -> Unit,
    cancel: () -> Unit,
    modifier: Modifier = Modifier,
) {
    BackHandler(onBack = cancel)
    val colors = LocalColors.current
    val density = LocalDensity.current.density
    val scroll = rememberScrollState()
    val draft = rememberSaveable(stateSaver = DraftSaver) { mutableStateOf(saved) }
    val rows = remember(draft, scroll, density, room) { Arranging(draft, scroll, density, room) }
    LaunchedEffect(rows, rows.pull) { rows.goOn() }
    LaunchedEffect(rows, rows.fallen) { rows.fall() }

    Column(modifier.fillMaxSize().padding(top = 6.dp)) {
        Header(cancel) {
            // What the gap shows is what is saved.
            rows.drop()
            done(rows.draft)
        }
        Column(Modifier.weight(1f).fillMaxWidth().verticalScroll(scroll, enabled = !rows.held)) {
            Label(
                "Drag a row to move it. Pull the bar to resize the touch area. Tap the eye to hide a row.",
                inter(13f, 500, 1.45f),
                Modifier.onSizeChanged { rows.above = it.height }.padding(start = 18.dp, end = 18.dp, bottom = 12.dp),
                colors.muted,
            )
            RowList(rows)
            Box(
                Modifier
                    .align(Alignment.CenterHorizontally)
                    .padding(bottom = 8.dp)
                    .clip(RoundedCornerShape(12.dp))
                    .clickable(role = Role.Button, onClick = rows::putBack)
                    .heightIn(min = SIDE)
                    .padding(horizontal = 16.dp, vertical = 8.dp),
                Alignment.Center,
            ) { Label("Put everything back", inter(13.5f, 700), color = colors.muted) }
        }
    }
}

@Composable
private fun Header(cancel: () -> Unit, done: () -> Unit) {
    val colors = LocalColors.current
    TextUpTo {
        Row(
            Modifier.fillMaxWidth().padding(start = 18.dp, end = 18.dp, top = 4.dp, bottom = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Label("Arrange", inter(22f, 750), Modifier.weight(1f), lines = 1)
            Box(
                Modifier
                    .clip(RoundedCornerShape(12.dp))
                    .clickable(role = Role.Button, onClick = cancel)
                    .heightIn(min = SIDE)
                    .padding(horizontal = 12.dp),
                Alignment.Center,
            ) { Label("Cancel", inter(14f, 700), color = colors.muted, lines = 1) }
            val touches = remember { MutableInteractionSource() }
            Box(
                Modifier
                    .clickable(touches, indication = null, role = Role.Button, onClick = done)
                    .heightIn(min = SIDE)
                    .padding(start = 4.dp),
                Alignment.Center,
            ) {
                Box(
                    Modifier
                        .clip(RoundedCornerShape(12.dp))
                        .background(colors.accent)
                        .indication(touches, LocalIndication.current)
                        .heightIn(min = 40.dp)
                        .padding(horizontal = 18.dp),
                    Alignment.Center,
                ) { Label("Done", inter(14f, 800), color = colors.onAccent, lines = 1) }
            }
        }
    }
}

@Composable
private fun RowList(rows: Arranging) {
    val colors = LocalColors.current
    val haptic = LocalHapticFeedback.current
    val order = rows.order
    val lifted = rows.lifted
    LaunchedEffect(lifted, order) {
        if (lifted != null) haptic.performHapticFeedback(HapticFeedbackType.LongPress)
    }
    // Where each row belongs. The touch area above it counts apart: it may change its height,
    // and what is under it follows at once.
    val places = PadRow.entries.map { row ->
        val above = order.takeWhile { it != row }
        val others = above.filter { it != PadRow.Pad }.fold(0f) { sum, each -> sum + each.height + GAP }
        Pair(
            animateFloatAsState(others, label = "row"),
            animateFloatAsState(if (PadRow.Pad in above) 1f else 0f, label = "area"),
        )
    }
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        // Five keys in a row, narrower than on the page: on a narrow phone their names are smaller.
        val most = ((maxWidth - SIDE * 2 - 24.dp) / 5 / 52.dp).coerceIn(0.7f, 1.3f)
        Layout({
            Box(
                Modifier
                    .padding(horizontal = SIDE)
                    .alpha(0.55f)
                    .dashedBorder(colors.accent, 14.dp, 2.dp)
                    .testTag("gap"),
            )
            PadRow.entries.forEach { row ->
                key(row) {
                    ArrangeRow(
                        rows, row, most,
                        hidden = row in rows.hidden, held = row == lifted,
                        first = order.first() == row, last = order.last() == row,
                    )
                }
            }
        }) { parts, given ->
            fun px(dp: Float) = (dp * density).roundToInt()
            val gap = rows.lifted?.let {
                val height = if (it == PadRow.Pad) rows.padHeight.toFloat() else it.height
                parts.first().measure(Constraints.fixed(given.maxWidth, px(height)))
            }
            val all = PadRow.entries.mapIndexed { i, row ->
                parts[i + 1].measure(Constraints.fixed(given.maxWidth, px(rows.height(row))))
            }
            layout(given.maxWidth, px(PadRow.entries.fold(0f) { sum, each -> sum + rows.height(each) + GAP })) {
                gap?.place(0, px(rows.top(rows.lifted ?: PadRow.Pad, rows.order)))
                PadRow.entries.forEachIndexed { i, row ->
                    val (others, area) = places[i]
                    val rest = others.value + area.value * (rows.height(PadRow.Pad) + GAP)
                    val over = row == rows.lifted || row == rows.fallen?.first
                    all[i].place(0, px(rows.placed(row, rest)), if (over) 1f else 0f)
                }
            }
        }
    }
}

@Composable
private fun ArrangeRow(
    rows: Arranging, row: PadRow, most: Float, hidden: Boolean, held: Boolean, first: Boolean, last: Boolean,
) {
    val colors = LocalColors.current
    val isPad = row == PadRow.Pad
    fun action(label: String, run: () -> Unit) = CustomAccessibilityAction(label) { run(); true }
    val actions = buildList {
        if (!first) add(action("Move up") { rows.move(row, -1) })
        if (!last) add(action("Move down") { rows.move(row, 1) })
        if (isPad) {
            add(action("Bigger") { rows.resize(rows.padHeight + STEP) })
            add(action("Smaller") { rows.resize(rows.padHeight - STEP) })
        } else {
            add(action(if (hidden) "Show" else "Hide") { rows.hide(row, !hidden) })
        }
    }
    Box(
        Modifier
            .graphicsLayer { rotationZ = if (held) -0.6f else 0f }
            .testTag("row ${row.id}")
            .semantics {
                contentDescription = row.label
                if (!isPad) stateDescription = if (hidden) "Hidden" else "Shown"
                customActions = actions
            },
    ) {
        if (held) {
            val shape = RoundedCornerShape(22.dp)
            Box(
                Modifier
                    .matchParentSize()
                    .padding(horizontal = 9.dp)
                    .higher(5.dp)
                    .shadow(18.dp, shape)
                    .background(colors.window)
                    .border(2.dp, colors.accent, shape),
            )
        }
        Row(
            Modifier.fillMaxSize().padding(bottom = if (isPad) BAR_BELOW.dp else 0.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                Modifier
                    // Higher than a low row, and clear of the next one.
                    .requiredSize(SIDE)
                    .testTag("grip ${row.id}")
                    .pulled(rows, { rows.lift(row) }, rows::drag, rows::drop)
                    .padding(start = 8.dp),
                Alignment.Center,
            ) { Glyph(R.drawable.ic_grip, 22.dp, if (held) colors.accent else colors.muted) }
            Box(Modifier.weight(1f).alpha(if (hidden) 0.35f else 1f)) {
                if (isPad) {
                    PadCard(rows.strip, rows::strip)
                } else {
                    TextUpTo(most) { Buttons(row) }
                }
            }
            if (isPad) {
                Spacer(Modifier.width(SIDE))
            } else {
                Box(
                    Modifier
                        .requiredSize(SIDE)
                        .clip(CircleShape)
                        .clickable(role = Role.Button) { rows.hide(row, !hidden) }
                        .semantics { contentDescription = "${if (hidden) "Show" else "Hide"} ${row.label}" }
                        .padding(end = 8.dp),
                    Alignment.Center,
                ) {
                    Glyph(if (hidden) R.drawable.ic_eye_off else R.drawable.ic_eye, 20.dp, colors.muted)
                }
            }
        }
        if (isPad) ResizeBar(rows, Modifier.align(Alignment.BottomCenter))
    }
}

/** A row as it is on "Keys & mouse", to look at only; the row around it has its name. */
@Composable
private fun Buttons(row: PadRow) = Box(Modifier.clearAndSetSemantics {}) {
    when (row) {
        PadRow.Pad -> Unit
        PadRow.Clicks -> ClicksRow(false) {}
        PadRow.Modifiers -> ModifiersRow(Shown) {}
        PadRow.Keys -> KeysRow(Shown, {}) {}
        PadRow.Keyboard -> KeyboardRow(enabled = false, typing = false) {}
    }
}

@Composable
private fun PadCard(strip: Strip, choose: (Strip) -> Unit) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(22.dp)
    Box(
        Modifier
            .fillMaxSize()
            .clip(shape)
            .background(colors.card)
            .dots(colors)
            .border(1.dp, colors.line, shape),
    ) {
        if (strip != Strip.Off) {
            val left = strip == Strip.Left
            Box(
                Modifier
                    .align(if (left) AbsoluteAlignment.CenterLeft else AbsoluteAlignment.CenterRight)
                    .clearAndSetSemantics { testTag = "strip" },
            ) { ScrollStrip(false, {}, {}, Modifier, left) }
        }
        Column(
            Modifier
                .align(Alignment.Center)
                .absolutePadding(
                    left = if (strip == Strip.Left) 40.dp else 0.dp, right = if (strip == Strip.Right) 40.dp else 0.dp,
                ),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(9.dp),
        ) {
            TextUpTo {
                Label("Scroll strip", inter(13.5f, 600), color = colors.muted, lines = 1)
                // "Left" is left of "Right" everywhere.
                CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
                    Row(
                        Modifier
                            .clip(RoundedCornerShape(12.dp))
                            .background(colors.window)
                            .padding(horizontal = 4.dp)
                            .selectableGroup(),
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Strip.entries.forEach { SideChoice(it.name, it == strip) { choose(it) } }
                    }
                }
            }
        }
    }
}

@Composable
private fun SideChoice(name: String, on: Boolean, choose: () -> Unit) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(9.dp)
    Box(
        Modifier
            .selectable(on, role = Role.RadioButton, onClick = choose)
            .heightIn(min = SIDE)
            .padding(vertical = 4.dp)
            .clip(shape)
            .background(if (on) colors.selected else colors.window)
            .then(if (on) Modifier.border(1.5.dp, colors.accent, shape) else Modifier)
            .widthIn(min = SIDE)
            .heightIn(min = 40.dp)
            .padding(horizontal = 6.dp),
        Alignment.Center,
    ) { Label(name, inter(12.5f, 700), color = if (on) colors.onSelected else colors.muted, lines = 1) }
}

/** On the lower edge of the touch area. Screen readers have "Bigger" and "Smaller" instead. */
@Composable
private fun ResizeBar(rows: Arranging, modifier: Modifier) {
    val colors = LocalColors.current
    Box(
        modifier
            // Into the gap below, but not over the next row.
            .offset(y = 9.dp)
            .clearAndSetSemantics { testTag = "resize" }
            .pulled(rows, rows::startResizing, rows::pullBar, rows::stopResizing)
            .heightIn(min = SIDE)
            .padding(horizontal = 12.dp),
        Alignment.BottomCenter,
    ) {
        TextUpTo {
            Row(
                Modifier
                    .padding(bottom = 9.dp)
                    .clip(CircleShape)
                    .background(colors.accent)
                    .heightIn(min = (BAR_BELOW * 2).dp)
                    .padding(horizontal = 14.dp),
                Arrangement.spacedBy(6.dp),
                Alignment.CenterVertically,
            ) {
                Glyph(R.drawable.ic_resize, 14.dp, colors.onAccent)
                Label("Pull to resize", inter(11.5f, 750), color = colors.onAccent, lines = 1)
            }
        }
    }
}

/**
 * A finger that pulls it up or down, in dp. [take] says whether it may; if so, [release]
 * comes at the end, whatever that is.
 */
private fun Modifier.pulled(key: Any, take: () -> Boolean, pull: (Float) -> Unit, release: () -> Unit) =
    pointerInput(key) {
        awaitEachGesture {
            val down = awaitFirstDown()
            var over = 0f
            val start = awaitVerticalTouchSlopOrCancellation(down.id) { change, by ->
                change.consume()
                over = by
            }
            if (start == null || !take()) return@awaitEachGesture
            try {
                pull(over / density)
                verticalDrag(start.id) {
                    val by = it.positionChange().y
                    it.consume()
                    pull(by / density)
                }
            } finally {
                release()
            }
        }
    }

/** Reaches over its place by this much at the top and at the bottom. */
private fun Modifier.higher(by: Dp) = layout { measurable, constraints ->
    val more = by.roundToPx()
    val all = measurable.measure(constraints.offset(vertical = more * 2))
    layout(all.width, all.height - more * 2) { all.place(0, -more) }
}
