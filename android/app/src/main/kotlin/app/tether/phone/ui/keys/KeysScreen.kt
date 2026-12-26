package app.tether.phone.ui.keys

import android.content.res.Configuration
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.zIndex
import app.tether.phone.R
import app.tether.phone.input.InputEvent
import app.tether.phone.input.Latch
import app.tether.phone.input.PadSettings
import app.tether.phone.input.PcModifier
import app.tether.phone.input.Touchpad
import app.tether.phone.input.Zoom
import app.tether.phone.link.Blocked
import app.tether.phone.ui.Dot
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.LocalBottomCover
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.Tile
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

data class KeysUi(
    val pcName: String,
    /** The PC is there and takes input. */
    val enabled: Boolean,
    /** It is there, but its Tether is too old for this. */
    val needsUpdate: Boolean = false,
    val blocked: Blocked? = null,
    val notice: String? = null,
    /** Goes up each time something did not reach the PC. */
    val lost: Int = 0,
    /** The PC can hold Ctrl, Win, Alt and Shift. */
    val modifiers: Boolean = false,
    /** The toggles that are on. */
    val mods: Map<PcModifier, Latch> = emptyMap(),
    /** The screen preview is on; `null` when this PC cannot show its screen. */
    val screen: Boolean? = null,
)

/** What the toggles and the Start key ask for, and when a finger left the pad. */
class KeysActions(
    val tap: (PcModifier) -> Unit = {},
    val start: () -> Unit = {},
    val lifted: () -> Unit = {},
    val screen: () -> Unit = {},
)

/** How the touch area answers a finger. */
class TouchFeel(
    /** 1 is the usual way. */
    val sensitivity: Float = 1f,
    /** `null` when this PC cannot zoom. */
    val zoom: Zoom? = null,
    /** Whether this PC has a middle button. */
    val middle: Boolean = false,
)

fun blockedMessage(blocked: Blocked): String = when (blocked) {
    Blocked.AdminWindow -> "Windows doesn't allow this on administrator windows"
    Blocked.LockScreen -> "Windows doesn't allow this on the lock screen"
}

private const val FADED = 0.42f

/** "Keys & mouse": the phone as the PC's touchpad and keyboard. */
@Composable
fun KeysScreen(
    ui: KeysUi,
    send: (List<InputEvent>) -> Unit,
    modifier: Modifier = Modifier,
    actions: KeysActions = KeysActions(),
    /**
     * The picture of the PC, above the pad while [KeysUi.screen] is on. Not inline
     * (the phone is lying down) it shows nothing there, but its full screen stays.
     */
    preview: (@Composable (inline: Boolean) -> Unit)? = null,
    feel: TouchFeel = TouchFeel(),
    settings: PadSettings = PadSettings(),
) {
    val context = LocalContext.current
    val field = remember { TypingField(context) }
    val currentSend by rememberUpdatedState(send)
    val held by rememberUpdatedState(ui.mods.isNotEmpty())
    field.onTyped = {
        currentSend(it)
        // What went as a shortcut is not text on the PC, so it is not kept here either.
        if (held) field.post(field::clear)
    }
    val lifted by rememberUpdatedState(actions.lifted)
    // The letters of a shortcut are easiest to find on an English keyboard.
    LaunchedEffect(held) { field.latin(held) }

    // A click or a key may move the caret on the PC: the keyboard starts afresh.
    fun act(events: List<InputEvent>) {
        if (events.any { it is InputEvent.Click || it is InputEvent.Button || it is InputEvent.Key }) field.clear()
        currentSend(events)
    }
    // What the PC has of the typing is unknown after a failure.
    LaunchedEffect(ui.lost) { field.clear() }
    // The keyboard does not outlive the screen it types from.
    DisposableEffect(field) { onDispose { field.hide() } }

    // Nothing here scrolls, so the pad and the buttons stay clear of the bar.
    val cover = LocalBottomCover.current
    Column(modifier.fillMaxSize().padding(start = 14.dp, end = 14.dp, top = 6.dp, bottom = 8.dp + cover)) {
        Header(ui, actions.screen)
        if (ui.needsUpdate) {
            Tile(Modifier.fillMaxWidth()) {
                Label(
                    "Update Tether on the PC to use this phone as its mouse and keyboard.",
                    inter(14f, 550, 1.4f),
                )
            }
            return@Column
        }
        val typing = WindowInsets.ime.getBottom(LocalDensity.current) > 0
        val message = (ui.blocked?.let(::blockedMessage) ?: ui.notice)?.let { it to (ui.blocked != null) }
        val layout = settings.layout
        // Upright only: lying down, the pad would be left no room.
        val upright = LocalConfiguration.current.orientation != Configuration.ORIENTATION_LANDSCAPE
        val under = layout.under(layout.visible)
        WithPreview(preview.takeIf { ui.screen == true }, under.dp, upright, Modifier.weight(1f)) { inner ->
        BoxWithConstraints(inner.alpha(if (ui.enabled) 1f else FADED)) {
            val row = @Composable { which: PadRow ->
                when (which) {
                    PadRow.Pad -> Pad(ui.enabled, feel, layout.strip, message, ::act) { lifted() }
                    PadRow.Clicks -> ClicksRow(ui.enabled, ::act)
                    PadRow.Modifiers -> ModifiersRow(ui, actions.tap)
                    PadRow.Keys -> KeysRow(ui, ::act) {
                        field.clear()
                        actions.start()
                    }
                    PadRow.Keyboard -> KeyboardRow(ui.enabled, typing) { if (typing) field.hide() else field.show() }
                }
            }
            // Lying down, a hidden row does not put the area back on top of the others.
            val rows = if (upright) under else layout.under(PadRow.entries)
            val short = maxHeight.value - rows < PadLayout.ROOMY
            // Then the touch area is beside the rows.
            val side = if (short && maxWidth >= 480.dp) layout.side() else null
            val fitted = if (side == null) layout.fit(maxHeight.value) else Fitted(listOf(PadRow.Pad), maxHeight.value)
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Column(Modifier.weight(1f)) {
                    fitted.rows.forEachIndexed { i, each ->
                        if (i > 0) Spacer(Modifier.height(gap(fitted.rows[i - 1], each).dp))
                        // Keeps what a finger holds the same one, wherever it goes.
                        key(each) {
                            if (each == PadRow.Pad) {
                                // Above the rows: a long message goes on over them. The weight has it measured
                                // last, so that pixels lost to rounding are its own and not the last row's.
                                Box(
                                    Modifier.zIndex(1f).weight(1f, fill = false).fillMaxWidth().height(fitted.pad.dp),
                                ) { row(each) }
                            } else {
                                row(each)
                            }
                        }
                    }
                }
                if (!side.isNullOrEmpty()) {
                    Column(
                        Modifier.width(280.dp).fillMaxHeight().verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) { side.forEach { row(it) } }
                }
            }
        }
        }
        // There, but not seen: the keyboard writes into it.
        AndroidView({ field }, Modifier.size(1.dp).graphicsLayer { alpha = 0f })
    }
    LaunchedEffect(ui.enabled) { if (!ui.enabled) field.hide() }
}

/** The picture gets no less than this, even with the phone's keyboard up. */
private val SMALLEST_PREVIEW = 110.dp

/** [content] with [preview] above it. The pad and the other rows come first: the picture gets what is left. */
@Composable
private fun WithPreview(
    preview: (@Composable (Boolean) -> Unit)?,
    /** What the rows take, without the pad. */
    under: Dp,
    inline: Boolean,
    modifier: Modifier,
    content: @Composable (Modifier) -> Unit,
) {
    if (preview == null) return content(modifier)
    BoxWithConstraints(modifier) {
        val most = with(LocalDensity.current) {
            // In whole pixels: a part of one too few, and [PadLayout.fit] would have a row go.
            var least = (under + PadLayout.ROOMY.dp).roundToPx()
            while (least.toDp() - under < PadLayout.ROOMY.dp) least++
            (constraints.maxHeight - least - 10.dp.roundToPx()).toDp().coerceAtLeast(SMALLEST_PREVIEW)
        }
        Column {
            Box(Modifier.heightIn(max = most)) { preview(inline) }
            if (inline) Spacer(Modifier.height(10.dp))
            content(Modifier.weight(1f))
        }
    }
}

@Composable
private fun Header(ui: KeysUi, toggleScreen: () -> Unit) {
    // With the screen's switch beside it, very large text would cut the title off.
    if (ui.screen == null) HeaderRow(ui, toggleScreen) else TextUpTo { HeaderRow(ui, toggleScreen) }
}

@Composable
private fun HeaderRow(ui: KeysUi, toggleScreen: () -> Unit) {
    val colors = LocalColors.current
    Row(
        Modifier.fillMaxWidth().padding(start = 4.dp, end = 4.dp, top = 8.dp, bottom = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Label("Keys & mouse", inter(22f, 750), Modifier.weight(1f), lines = 1)
        Row(
            Modifier.clip(RoundedCornerShape(50)).background(colors.card).padding(horizontal = 12.dp, vertical = 7.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(7.dp),
        ) {
            Dot(if (ui.enabled || ui.needsUpdate) colors.ok else colors.muted)
            Label(ui.pcName, inter(12.5f, 650), color = colors.muted, lines = 1)
        }
        ui.screen?.let { on ->
            Box(
                Modifier
                    .size(40.dp)
                    .clip(RoundedCornerShape(12.dp))
                    .background(if (on) colors.accent else colors.card)
                    .toggleable(value = on, role = Role.Switch) { toggleScreen() }
                    .semantics { contentDescription = "Show the PC's screen" },
                Alignment.Center,
            ) { Glyph(R.drawable.ic_monitor, 20.dp, if (on) colors.onAccent else colors.text) }
        }
    }
}

/** Where something that fingers hold is now: when it moves under them, they have not moved. */
internal class Place {
    private var held: LayoutCoordinates? = null
    val inRoot: Offset get() = held?.takeIf { it.isAttached }?.positionInRoot() ?: Offset.Zero

    /** Directly before the `pointerInput` it is for. Moving recomposes nothing. */
    val modifier = Modifier.onPlaced { held = it }
}

/** The fingers on the pad, in dp, handed to [Touchpad]; measured from the root when its [place] may change. */
internal suspend fun PointerInputScope.fingers(touchpad: Touchpad, place: Place? = null, lifted: () -> Unit) {
    try {
        awaitPointerEventScope {
            while (true) {
                val event = awaitPointerEvent()
                val from = place?.inRoot ?: Offset.Zero
                for (change in event.changes) {
                    val id = change.id.value
                    val at = change.uptimeMillis
                    val x = (from.x + change.position.x) / density
                    val y = (from.y + change.position.y) / density
                    when {
                        // Consumed before it came here: the system took the gesture away.
                        change.isConsumed -> touchpad.cancel()
                        change.pressed && !change.previousPressed -> touchpad.down(id, x, y, at)
                        !change.pressed && change.previousPressed -> {
                            touchpad.move(id, x, y, at)
                            touchpad.up(id, at)
                        }
                        change.pressed -> touchpad.move(id, x, y, at)
                    }
                    change.consume()
                }
                if (event.changes.none { it.pressed }) lifted()
            }
        }
    } finally {
        touchpad.cancel()
        lifted()
    }
}
