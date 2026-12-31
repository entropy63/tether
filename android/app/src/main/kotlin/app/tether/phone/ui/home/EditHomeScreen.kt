package app.tether.phone.ui.home

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitLongPressOrCancellation
import androidx.compose.foundation.gestures.awaitTouchSlopOrCancellation
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.layoutId
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionInParent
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
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.link.DownloadsCard
import app.tether.phone.link.SongUi
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.LocalBottomCover
import app.tether.phone.ui.Label
import app.tether.phone.ui.PAGE_TITLE
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.Tile
import app.tether.phone.ui.dashedBorder
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlin.math.roundToInt

private val SHAPE = RoundedCornerShape(18.dp)
private val TOUCH = 48.dp

/** The boxes here do nothing at all. */
private val Dead = BoxActions()

/**
 * The boxes of Home to be moved, made small or wide, removed and put back. Nothing here reaches the PC,
 * and every change is kept at once.
 */
@Composable
fun EditHomeScreen(
    ui: HomeUi,
    layouts: HomeLayouts,
    save: (HomeLayout) -> Unit,
    done: () -> Unit,
    modifier: Modifier = Modifier,
    phoneName: String = "",
    /** As for [HomeScreen]. */
    clock: () -> Long = { 0 },
    wallTime: () -> Long = System::currentTimeMillis,
    song: SongUi? = null,
    downloads: DownloadsCard? = null,
) {
    val columns = homeColumns()
    val usual = HomeLayouts().of(columns)
    val sight = homeSight(ui)
    val density = LocalDensity.current.density
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    val scroll = rememberScrollState()
    val keep by rememberUpdatedState(save)
    val home = remember(columns, density, rtl, scroll) {
        HomeArranging(layouts.of(columns), sight, scroll, density, rtl) { keep(it) }
    }
    SideEffect { home.sight = sight }
    LaunchedEffect(home, home.pull) { home.goOn() }
    LaunchedEffect(home, home.show) { home.showIt() }
    /** What was there before "Reset": one for the narrow page and one for the wide one, which are reset apart. */
    val narrowBefore = rememberSaveable { mutableStateOf<String?>(null) }
    val wideBefore = rememberSaveable { mutableStateOf<String?>(null) }
    var before by if (columns == 1) narrowBefore else wideBefore

    fun leave() {
        home.drop()
        done()
    }
    BackHandler(onBack = ::leave)
    Column(modifier.fillMaxSize().padding(top = 6.dp)) {
        Header(
            undo = before != null,
            reset = before != null || home.draft != usual,
            onReset = {
                val was = before
                before = if (was == null) home.draft.encode() else null
                home.replace(if (was == null) usual else HomeLayout.decode(was, usual))
            },
            done = ::leave,
        )
        Column(
            Modifier
                .weight(1f)
                .fillMaxWidth()
                .verticalScroll(scroll, enabled = home.lifted == null),
        ) {
            val away = home.draft.away(sight)
            if (away.isNotEmpty()) Removed(away, home::putBack)
            // The red minus of the first box is touched up to 16 dp above it, and 14 dp beside it.
            val around = Modifier.padding(start = 14.dp, end = 14.dp, top = 16.dp, bottom = 20.dp + LocalBottomCover.current)
            Boxes(home, sight, around) { box ->
                HomeBoxView(
                    box, home.draft.isWide(box),
                    whole = home.layout.isAlone(box, sight),
                    ui, song, Dead, phoneName, HomeClock(clock, wallTime), Modifier.fillMaxSize(), downloads,
                )
            }
        }
    }
}

@Composable
private fun Header(undo: Boolean, reset: Boolean, onReset: () -> Unit, done: () -> Unit) {
    val colors = LocalColors.current
    Row(
        Modifier.fillMaxWidth().padding(start = 18.dp, end = 14.dp, top = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Label("Edit Home", PAGE_TITLE)
            Label("Hold and drag to move a box.", inter(12.5f, 450), Modifier.padding(top = 3.dp), colors.muted)
        }
        HeadButton(if (undo) "Undo" else "Reset", colors.card, colors.text, reset, onReset)
        HeadButton("Done", colors.accent, colors.onAccent, true, done)
    }
}

/** 44 dp to see and 48 to touch. */
@Composable
private fun HeadButton(text: String, fill: Color, ink: Color, enabled: Boolean, onClick: () -> Unit) {
    val touches = remember { MutableInteractionSource() }
    Box(
        Modifier
            .clickable(touches, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .heightIn(min = TOUCH)
            .padding(vertical = 2.dp)
            .alpha(if (enabled) 1f else FADED),
        Alignment.Center,
    ) {
        Box(
            Modifier
                .clip(RoundedCornerShape(13.dp))
                .background(fill)
                .indication(touches, LocalIndication.current)
                .heightIn(min = 44.dp)
                .padding(horizontal = 14.dp),
            Alignment.Center,
        ) { TextUpTo { Label(text, inter(13.5f, 700), color = ink, lines = 1) } }
    }
}

/** The boxes that were taken off Home. */
@Composable
private fun Removed(boxes: List<HomeBox>, putBack: (HomeBox) -> Unit) {
    val colors = LocalColors.current
    Tile(Modifier.fillMaxWidth().padding(start = 14.dp, end = 14.dp, top = 10.dp).testTag("removed"), padding = PaddingValues(14.dp, 12.dp)) {
        Label("Removed. Tap to put back.", inter(12.5f, 450), Modifier.padding(bottom = 7.dp), colors.muted)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            boxes.forEach { box ->
                key(box) {
                    val touches = remember { MutableInteractionSource() }
                    Box(
                        Modifier
                            .clickable(touches, null, role = Role.Button, onClickLabel = "Put back") { putBack(box) }
                            .heightIn(min = TOUCH)
                            .padding(vertical = 2.dp)
                            .testTag("put back ${box.id}"),
                    ) {
                        Row(
                            Modifier
                                .clip(RoundedCornerShape(13.dp))
                                .background(colors.raise)
                                .indication(touches, LocalIndication.current)
                                .heightIn(min = 44.dp)
                                .padding(start = 10.dp, end = 13.dp),
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Glyph(R.drawable.ic_plus, 17.dp)
                            Label(box.label, inter(13f, 700))
                        }
                    }
                }
            }
        }
    }
}

/** All boxes on one floor, so that one can go from any place to any other under the finger. */
@Composable
private fun Boxes(home: HomeArranging, sight: Sight, modifier: Modifier, content: @Composable (HomeBox) -> Unit) {
    val colors = LocalColors.current
    val haptic = LocalHapticFeedback.current
    val lifted = home.lifted
    val layout = home.layout
    LaunchedEffect(lifted, layout) {
        if (lifted != null) haptic.performHapticFeedback(HapticFeedbackType.LongPress)
    }
    val seen = layout.columns.indices.flatMap { layout.seen(it, sight) }
    Layout({
        // Always in the same order, or a box would lose its finger.
        HomeBox.entries.filter { it in seen }.forEach { box ->
            key(box) { EditBox(home, box, sight, number = seen.indexOf(box) + 1, of = seen.size) { content(box) } }
        }
        if (lifted != null) {
            Box(
                Modifier
                    .layoutId("gap")
                    .clip(SHAPE)
                    .background(colors.accent.copy(alpha = 0.1f))
                    .dashedBorder(colors.accent, 18.dp, 2.dp)
                    .testTag("gap"),
            )
        }
    }, modifier.fillMaxWidth().onPlaced { home.above = it.positionInParent().y }) { parts, given ->
        val width = given.maxWidth.toFloat()
        home.width = width
        val by = parts.associateBy { it.layoutId }
        // The lifted box stays as wide as it was, whatever the place under it is like.
        val flat = Room(width, home.gap) { 0f }
        val widths = flat.places(layout, sight).mapValues { (box, at) ->
            if (box == lifted) flat.widthOf(home.draft.columns, box, sight) else at.width
        }
        val heights = seen.associateWith { box ->
            by.getValue(box).maxIntrinsicHeight(widths.getValue(box).roundToInt()).toFloat().also { home.measured(box, it) }
        }
        val places = Room(width, home.gap) { heights.getValue(it) }.places(layout, sight)
        val all = seen.associateWith { box ->
            val high = if (box == lifted) heights.getValue(box) else places.getValue(box).height
            by.getValue(box).measure(Constraints.fixed(widths.getValue(box).roundToInt(), high.roundToInt()))
        }
        val gap = lifted?.let(places::get)?.let { at ->
            home.standing.getValue(lifted) to
                by["gap"]?.measure(Constraints.fixed(at.width.roundToInt(), at.height.roundToInt()))
        }
        places.forEach { (box, at) -> home.standing.getValue(box).goTo(Offset(at.x, at.y)) }
        layout(given.maxWidth, places.values.maxOfOrNull { (it.y + it.height).roundToInt() } ?: 0) {
            lifted?.let(places::get)?.let { gap?.second?.placeRelative(it.x.roundToInt(), it.y.roundToInt()) }
            // In reading order: a keyboard goes through them as they are placed.
            all.forEach { (box, part) ->
                val at = if (box == lifted) home.liftedAt() else home.standing.getValue(box).now
                part.placeRelative(at.x.roundToInt(), at.y.roundToInt(), if (box == home.over) 1f else 0f)
            }
        }
    }
}

@Composable
private fun EditBox(
    home: HomeArranging, box: HomeBox, sight: Sight, number: Int, of: Int, content: @Composable () -> Unit,
) {
    val colors = LocalColors.current
    val held = home.lifted == box
    val wide = home.draft.isWide(box)
    val standing = home.standing.getValue(box)
    LaunchedEffect(standing, standing.ways) { standing.go() }
    DisposableEffect(standing) { onDispose(standing::forget) }
    var focused by remember { mutableStateOf(false) }
    fun action(label: String, run: () -> Unit) = CustomAccessibilityAction(label) { run(); true }
    val actions = buildList {
        if (home.canMove(box, -1)) add(action("Move up") { home.move(box, -1) })
        if (home.canMove(box, 1)) add(action("Move down") { home.move(box, 1) })
        if (home.draft.columns.size == 2) {
            add(action(if (home.draft.columnOf(box) == 0) "Move to the second column" else "Move to the first column") {
                home.moveAcross(box)
            })
        }
        if (box.canBeWide) add(action(if (wide) "Make small" else "Make wide") { home.resize(box, !wide) })
        add(action("Remove") { home.remove(box) })
    }
    Box(
        Modifier
            .layoutId(box)
            // Only drawn askew: the finger's way is not to turn with it.
            .drawWithContent { rotate(if (held) -1.6f else 0f) { this@drawWithContent.drawContent() } }
            .testTag("edit ${box.id}")
            .onFocusChanged { focused = it.isFocused }
            .onKeyEvent { focused && it.type == KeyEventType.KeyDown && home.key(box, it.key) }
            .focusable()
            .semantics {
                contentDescription = box.label
                stateDescription = "${if (wide) "Wide" else "Small"}, $number of $of"
                customActions = actions
            },
    ) {
        Box(
            Modifier
                .fillMaxSize()
                .then(if (held) Modifier.shadow(18.dp, SHAPE).background(colors.window) else Modifier.alpha(0.38f))
                .focusProperties { canFocus = false }
                .clearAndSetSemantics {},
            propagateMinConstraints = true,
        ) { content() }
        // Over all of the box: no finger comes through to its buttons.
        Box(
            Modifier
                .matchParentSize()
                .border(if (held || focused) 2.dp else 1.5.dp, if (held || focused) colors.accent else colors.line, SHAPE)
                .pulled(home, box, hold = true),
        )
        Tool(home, box, wide, held, Modifier.align(Alignment.CenterEnd).padding(end = 9.dp))
        Minus(box, Modifier.align(Alignment.TopStart)) { home.remove(box) }
    }
}

/** The handle, and the button that makes the box small or wide. */
@Composable
private fun Tool(home: HomeArranging, box: HomeBox, wide: Boolean, held: Boolean, modifier: Modifier) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(14.dp)
    Row(
        modifier
            .shadow(6.dp, shape)
            .background(colors.raise)
            .border(1.dp, colors.line, shape)
            .height(TOUCH),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier.size(TOUCH).testTag("grip ${box.id}").pulled(home, box, hold = false),
            Alignment.Center,
        ) { Glyph(R.drawable.ic_grip, 22.dp, if (held) colors.accent else colors.muted) }
        if (box.canBeWide) {
            Box(Modifier.width(1.dp).fillMaxHeight().background(colors.line))
            val name = if (wide) "Make ${box.label} small" else "Make ${box.label} wide"
            Row(
                Modifier
                    .fillMaxHeight()
                    .clickable(role = Role.Button) { home.resize(box, !wide) }
                    .testTag("size ${box.id}")
                    .semantics { contentDescription = name }
                    .padding(horizontal = if (wide) 11.dp else 14.5.dp),
                horizontalArrangement = Arrangement.spacedBy(7.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Glyph(R.drawable.ic_wider, 19.dp, colors.onSelected)
                if (wide) TextUpTo { Label("Make small", inter(12.5f, 700), color = colors.onSelected, lines = 1) }
            }
        }
    }
}

/** 26 dp to see, over the corner of the box, and 48 to touch. */
@Composable
private fun Minus(box: HomeBox, modifier: Modifier, remove: () -> Unit) {
    val colors = LocalColors.current
    Box(
        modifier
            .offset((-14).dp, (-16).dp)
            .size(TOUCH)
            .clip(CircleShape)
            .clickable(role = Role.Button, onClick = remove)
            .testTag("remove ${box.id}")
            .semantics { contentDescription = "Remove ${box.label}" },
    ) {
        Box(
            Modifier
                .offset(6.dp, 8.dp)
                .size(26.dp)
                .background(colors.window, CircleShape)
                .background(colors.danger, CircleShape),
            Alignment.Center,
        ) { Glyph(R.drawable.ic_minus, 16.dp, colors.onDanger) }
    }
}

/** The arrows of a keyboard move the box that has the focus; at an end they go on to the next thing. */
private fun HomeArranging.key(box: HomeBox, key: Key): Boolean = when (key) {
    Key.DirectionUp -> move(box, -1)
    Key.DirectionDown -> move(box, 1)
    Key.Delete -> {
        remove(box)
        true
    }
    else -> false
}

/** A finger that takes the box along: at once ([hold] false), or after it was held, for the page is moved there too. */
private fun Modifier.pulled(home: HomeArranging, box: HomeBox, hold: Boolean) = pointerInput(home, box, hold) {
    awaitEachGesture {
        val down = awaitFirstDown()
        var over = Offset.Zero
        val start = if (hold) {
            awaitLongPressOrCancellation(down.id)
        } else {
            awaitTouchSlopOrCancellation(down.id) { change, by ->
                change.consume()
                over = by
            }
        }
        if (start == null || !home.lift(box, if (hold) down.position.y else null)) return@awaitEachGesture
        try {
            home.drag(over)
            drag(start.id) {
                val by = it.positionChange()
                it.consume()
                home.drag(by)
            }
        } finally {
            home.drop()
        }
    }
}
