package app.tether.phone.ui.screen

import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.Surface
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.keepScreenOn
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.layoutId
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import app.tether.phone.R
import app.tether.phone.screen.PcScreen
import app.tether.phone.screen.PcSize
import app.tether.phone.screen.Quality
import app.tether.phone.screen.ScreenPhase
import app.tether.phone.screen.ScreenUi
import app.tether.phone.ui.Choice
import app.tether.phone.ui.Glyph
import app.tether.phone.link.Command
import app.tether.phone.link.ScreenScale
import app.tether.phone.ui.Label
import app.tether.phone.ui.Sheet
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.keyboardOpen
import app.tether.phone.ui.keys.KEYS_SIDES
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/** What the preview shows instead of a picture, and whether a tap tries again. */
internal fun words(phase: ScreenPhase): Pair<String, Boolean>? = when (phase) {
    ScreenPhase.Connecting -> "Connecting…" to false
    ScreenPhase.Showing -> null
    ScreenPhase.Hidden ->
        "Nothing to show for now: Windows is locked or asking for permission, or the screen is off." to false
    ScreenPhase.SwitchedOff ->
        "On the PC, open Tether, Phones, and turn on “Let the phone see this screen”. Then tap here." to true
    ScreenPhase.Unavailable -> "This PC cannot show its screen." to false
    ScreenPhase.Stopped -> "Stopped on the PC, and the switch there is now off." to true
    ScreenPhase.Lost -> "The picture stopped. Tap to try again." to true
    ScreenPhase.NoPicture -> "The PC couldn't make a picture of its screen. Tap to try again." to true
    ScreenPhase.NothingToSee ->
        "The PC has nothing to show. Its screen may be off, or its lid closed. Tap to try again." to true
    ScreenPhase.NotDrawn -> "The PC sends its screen, but it can't be shown here. Tap to try again." to true
}

data class PaneUi(
    val screen: ScreenUi,
    val quality: Quality,
    /** Mobile data: nothing starts before this is tapped. */
    val waiting: Boolean = false,
    /** The display scale of the screen shown, when the PC lets it be changed. */
    val scale: ScreenScale? = null,
    /** The PC's screens, also while a picture is only on its way. */
    val screens: List<PcScreen> = screen.info?.screens.orEmpty(),
    /** The one of [screens] in the picture, or asked for. */
    val shown: PcScreen? = screens.firstOrNull { it.id == screen.info?.screen },
    /** What this phone does reaches administrator windows too. */
    val adminWindows: Boolean = false,
)

/** A place to draw on has come ([here]) or gone. */
fun interface OnSurface {
    fun changed(surface: Surface, here: Boolean)
}

/**
 * The small picture of the PC above the touchpad, in the screen's own shape and from one
 * edge of the phone to the other, and the row of its choices.
 */
@Composable
fun ScreenPane(
    ui: PaneUi,
    onSurface: OnSurface,
    start: () -> Unit,
    settings: () -> Unit,
    modifier: Modifier = Modifier,
    fullScreen: () -> Unit = {},
    run: (Command) -> Unit = {},
    /** Choose another of the PC's screens. */
    pick: () -> Unit = {},
    pointer: () -> Pair<Float, Float>? = { ui.screen.pointer },
    /** The phone's keyboard is up: the picture stands alone, only a scale on trial keeps its buttons. */
    typing: Boolean = keyboardOpen(),
    zoom: PreviewZoom = remember { PreviewZoom() },
) {
    val colors = LocalColors.current
    val info = ui.screen.info
    val known = ui.shown?.takeIf { it.width > 0 && it.height > 0 }
    val shape = when {
        info != null -> info.width.toFloat() / info.height
        // Before the picture comes, its place is already the right one.
        known != null -> known.width.toFloat() / known.height
        else -> 16f / 9f
    }
    SideEffect { if (info != null) zoom.shows(info.screen, shape) }
    BoxWithConstraints(modifier.fillMaxWidth()) {
    // Short of room (a low window): without the row, and the full screen button beside the
    // picture. Its place is kept free also while there is no picture.
    val roomy = maxHeight >= 180.dp
    val beside = if (roomy || typing) 0.dp else 56.dp + KEYS_SIDES
    Column {
        val message = if (ui.waiting) "Tap to show the screen. It uses mobile data." to true
        else words(ui.screen.phase)
        BoxWithConstraints(Modifier.weight(1f, fill = false)) {
            // As wide as the phone, if there is the height for it; an upright screen is no taller
            // than a wide one.
            val tallest = if (shape >= 1f) maxHeight else minOf(maxWidth * 9 / 16, maxHeight)
            val width = minOf(maxWidth - beside, tallest * shape)
            // In the middle, or as far from it as the button needs.
            val left = minOf((maxWidth - width) / 2, maxWidth - beside - width)
            // The band has what the picture leaves of the phone's width, and all of it for words.
            Box(
                Modifier
                    .fillMaxWidth()
                    .height(maxOf(width / shape, if (roomy) 0.dp else 48.dp))
                    .background(colors.card)
                    .testTag("preview band"),
            ) {
                Box(
                    Modifier
                        .align(Alignment.BottomStart)
                        .padding(start = left)
                        .size(width, width / shape)
                        .clipToBounds()
                        .testTag("preview")
                        .semantics { contentDescription = "The PC's screen" }
                        // None of it is for the PC.
                        .then(if (message == null) Modifier.pointerInput(zoom) { zoom.fingers(this) } else Modifier),
                ) {
                    if (!ui.waiting) {
                        Box(Modifier.fillMaxSize().enlarged(zoom).testTag("enlarged")) { Picture(onSurface) }
                        // The arrow stays as small as it is.
                        Pointer { pointer()?.let { zoom.part.place(it) } }
                    }
                    if (message == null) {
                        FollowPointer(zoom, pointer)
                        ZoomLabel(zoom, Modifier.align(AbsoluteAlignment.TopLeft))
                    }
                }
                if (message != null) {
                    Box(
                        Modifier
                            .fillMaxSize()
                            .background(colors.card)
                            .then(
                                if (message.second) Modifier.clickable(role = Role.Button, onClick = start)
                                else Modifier,
                            )
                            .padding(14.dp),
                        Alignment.Center,
                    ) {
                        TextUpTo {
                            Label(message.first, inter(13f, 550, 1.4f), color = colors.muted, align = TextAlign.Center)
                        }
                    }
                } else if (!roomy && !typing) {
                    // On the band, so one step lighter than it.
                    FullScreenButton(
                        48.dp, Modifier.align(Alignment.BottomEnd).padding(end = KEYS_SIDES), fullScreen, colors.raise,
                    )
                }
            }
        }
        if (if (typing) ui.scale?.undo != null else roomy) {
            Buttons(Modifier.fillMaxWidth().padding(start = KEYS_SIDES, end = KEYS_SIDES, top = 8.dp)) {
                val scale = ui.scale
                if (scale?.undo != null) {
                    // A new scale is on trial, wherever it was chosen.
                    Chip("Keep ${scale.percent}%", "Keep the new display scale") {
                        run(Command.KeepScale)
                    }
                    Chip("Back to ${scale.undo}%", "Go back to the old display scale") {
                        run(Command.SetScale(scale.x, scale.y, scale.undo))
                    }
                } else {
                    if (ui.screens.size > 1) {
                        val name = ui.shown?.name ?: "Screen"
                        Chip(name, "Screen to show, $name", Modifier.layoutId(Part.Name), R.drawable.ic_monitor, pick)
                    }
                    Chip(ui.quality.label, "Preview settings", onClick = settings)
                    if (scale != null) Chip("Scale ${scale.percent}%", "PC display scale", onClick = settings)
                }
                if (typing) return@Buttons
                if (message == null) {
                    FullScreenButton(CHIP, Modifier.layoutId(Part.Full), fullScreen)
                } else if (!ui.waiting && ui.screen.phase == ScreenPhase.Connecting) {
                    // It comes in a moment: nothing moves then.
                    Spacer(Modifier.layoutId(Part.Full).size(48.dp, CHIP))
                }
            }
        }
    }
    }
}

/** Behind a button that lies on the picture. */
internal val SHADE = Color(0x99000000)

private val CHIP = 40.dp

/** The children of [Buttons] that are not like the others. */
private enum class Part { Name, Full }

/**
 * The buttons under the picture: each as wide as its words, with some air, and the name of
 * the screen takes what is left. A long name gives way; what then still finds no room, on
 * a narrow phone with large text, goes to a second line. The text grows a little less than
 * elsewhere: so "Main screen" is still whole beside the others.
 */
@Composable
private fun Buttons(modifier: Modifier, content: @Composable () -> Unit) = TextUpTo(1.2f) {
    Layout(content, modifier) { all, constraints ->
        val gap = 6.dp.roundToPx()
        val room = constraints.maxWidth
        val full = all.indexOfFirst { it.layoutId == Part.Full }
        val name = all.indexOfFirst { it.layoutId == Part.Name }
        val wanted = all.map { it.maxIntrinsicWidth(Constraints.Infinity) }
        // Of the name, the icon and about "Main screen" at least.
        val least = wanted.mapIndexed { i, wide -> if (i == name) minOf(wide, (28.dp + 80.sp.toDp()).roundToPx()) else wide }
        fun fits(line: List<Int>) = line.sumOf { least[it] } + gap * (line.size - 1) <= room
        val lines = mutableListOf(listOf<Int>())
        for (i in all.indices) {
            val line = lines.last()
            when {
                line.isEmpty() || fits(line + i) -> lines[lines.lastIndex] = line + i
                // Full screen does not stand alone.
                i == full && line.size > 1 && fits(listOf(line.last(), i)) -> {
                    lines[lines.lastIndex] = line.dropLast(1)
                    lines += listOf(line.last(), i)
                }
                else -> lines += listOf(i)
            }
        }
        val high = CHIP.roundToPx()
        // So far apart that each has its 48 dp for a finger.
        val step = 48.dp.roundToPx()
        val placed = lines.map { line ->
            val chips = line - full
            val spare = room - gap * (line.size - 1) - line.sumOf { wanted[it] }
            val each = if (chips.isEmpty()) 0 else spare / chips.size
            val air = if (name in line) each.coerceIn(0, 20.dp.roundToPx()) else each
            line.map { i ->
                val more = when (i) {
                    full -> 0
                    name -> spare - air * (chips.size - 1)
                    else -> air
                }
                all[i].measure(Constraints.fixed((wanted[i] + more).coerceIn(0, room), high))
            }
        }
        layout(room, step * (lines.size - 1) + high) {
            placed.forEachIndexed { row, line ->
                var x = 0
                for (button in line) {
                    button.placeRelative(x, row * step)
                    x += button.width + gap
                }
            }
        }
    }
}

@Composable
private fun FullScreenButton(
    high: Dp,
    modifier: Modifier,
    onClick: () -> Unit,
    fill: Color = LocalColors.current.card,
) {
    Box(
        modifier
            .size(48.dp, high)
            .clip(RoundedCornerShape(12.dp))
            .background(fill)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = "Full screen" },
        Alignment.Center,
    ) { Glyph(R.drawable.ic_fullscreen, 22.dp, LocalColors.current.text) }
}

@Composable
private fun Chip(
    label: String,
    description: String,
    modifier: Modifier = Modifier,
    icon: Int? = null,
    onClick: () -> Unit,
) {
    val colors = LocalColors.current
    Box(
        modifier
            .height(CHIP)
            .clip(RoundedCornerShape(12.dp))
            .background(colors.card)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description }
            .padding(horizontal = 4.dp),
        Alignment.Center,
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
            if (icon != null) Glyph(icon, 16.dp, colors.text)
            Label(label, inter(13f, 700), lines = 1)
        }
    }
}

@Composable
internal fun Picture(onSurface: OnSurface, stayOn: Boolean = true) {
    AndroidView(
        { context ->
            SurfaceView(context).apply {
                holder.addCallback(object : SurfaceHolder.Callback {
                    override fun surfaceCreated(holder: SurfaceHolder) = onSurface.changed(holder.surface, true)
                    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) = Unit
                    override fun surfaceDestroyed(holder: SurfaceHolder) = onSurface.changed(holder.surface, false)
                })
            }
        },
        // Watching is not touching: the phone's screen stays on meanwhile.
        if (stayOn) Modifier.fillMaxSize().keepScreenOn() else Modifier.fillMaxSize(),
    )
}

/**
 * An arrow where the PC's pointer is: it is sent apart from the video, up to 60 times a
 * second. So it is asked for only while drawing, and nothing is composed again for it.
 */
@Composable
internal fun Pointer(pointer: () -> Pair<Float, Float>?) {
    Canvas(Modifier.fillMaxSize()) {
        val at = pointer() ?: return@Canvas
        val (x, y) = size.width * at.first to size.height * at.second
        val unit = 1.dp.toPx()
        val arrow = Path().apply {
            moveTo(x, y)
            lineTo(x, y + 12 * unit)
            lineTo(x + 3 * unit, y + 9.5f * unit)
            lineTo(x + 5.5f * unit, y + 14 * unit)
            lineTo(x + 8 * unit, y + 12.8f * unit)
            lineTo(x + 5.6f * unit, y + 8.6f * unit)
            lineTo(x + 9.5f * unit, y + 8.4f * unit)
            close()
        }
        drawPath(arrow, Color.White)
        drawPath(arrow, Color.Black, style = Stroke(unit))
    }
}

/** Resolution, frame rate and what they may use. */
@Composable
fun PreviewSettingsSheet(
    quality: Quality,
    metered: Boolean,
    onQuality: (Quality) -> Unit,
    onDismiss: () -> Unit,
    scale: ScreenScale? = null,
    p1440: Boolean = false,
    size: PcSizeUi = PcSizeUi(),
    onSize: (PcSize?) -> Unit = {},
    askSizes: () -> Unit = {},
    run: (Command) -> Unit = {},
) {
    Sheet(onDismiss) { PreviewSettings(quality, metered, onQuality, scale, p1440, size, onSize, askSizes, run) }
}

@Composable
fun PreviewSettings(
    quality: Quality,
    metered: Boolean,
    onQuality: (Quality) -> Unit,
    scale: ScreenScale? = null,
    /** The PC can send 1440 lines. */
    p1440: Boolean = false,
    size: PcSizeUi = PcSizeUi(),
    onSize: (PcSize?) -> Unit = {},
    /** Once more, after the PC did not say. */
    askSizes: () -> Unit = {},
    run: (Command) -> Unit = {},
) {
    val colors = LocalColors.current
    @Composable
    fun heading(text: String) =
        Label(text, inter(12.5f, 650), Modifier.padding(top = 14.dp, bottom = 8.dp), colors.muted)

    @Composable
    fun <T> choices(all: List<T>, chosen: T?, name: (T) -> String, pick: (T) -> Unit) =
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp)) {
            all.forEach { each ->
                Choice(each == chosen, { pick(each) }, Modifier.weight(1f)) {
                    TextUpTo { Label(name(each), inter(13f, 700), lines = 1) }
                }
            }
        }

    Label("Preview settings", inter(19f, 750))
    heading("Resolution")
    choices(Quality.heights(p1440), quality.height, { "${it}p" }) { onQuality(quality.copy(height = it)) }
    heading("Frames a second")
    choices(Quality.RATES, quality.fps, { "$it" }) { onQuality(quality.copy(fps = it)) }
    Label(
        "Uses at most ${quality.perHour}. A still screen uses much less.",
        inter(13f, 550, 1.4f), Modifier.padding(top = 12.dp),
    )
    Label(
        if (metered) "These are your choices for mobile data." else "Mobile data keeps its own choices.",
        inter(12f, 450, 1.4f), Modifier.padding(top = 4.dp), colors.muted,
    )
    if (size.can != null) {
        heading("PC resolution")
        PcResolution(size, onSize, askSizes)
    }
    if (scale != null) {
        heading("Display scale on the PC")
        val back = scale.undo
        if (back != null) {
            Label(
                "Keep ${scale.percent}%? It goes back to $back% by itself in a few seconds.",
                inter(13f, 550, 1.4f), Modifier.padding(bottom = 8.dp),
            )
            val answers = listOf(
                "Keep" to Command.KeepScale,
                "Go back" to Command.SetScale(scale.x, scale.y, back),
            )
            choices(answers, null, { it.first }) { run(it.second) }
        } else {
            scale.choices.chunked(4).forEach { row ->
                Row(Modifier.fillMaxWidth().padding(bottom = 6.dp), Arrangement.spacedBy(6.dp)) {
                    row.forEach { percent ->
                        Choice(percent == scale.percent, {
                            if (percent != scale.percent) run(Command.SetScale(scale.x, scale.y, percent))
                        }, Modifier.weight(1f)) {
                            TextUpTo { Label("$percent%", inter(13f, 700), lines = 1) }
                        }
                    }
                    // A short last row keeps the width of the others.
                    repeat(4 - row.size) { Spacer(Modifier.weight(1f)) }
                }
            }
            // It is for the size the phone has set.
            Label(
                size.goesBack?.plus(" ").orEmpty() + "Windows suggests ${scale.recommended}%. It changes how large things look on the PC; " +
                    "some open apps look blurry until restarted.",
                inter(12f, 450, 1.4f), color = colors.muted,
            )
        }
    }
}
