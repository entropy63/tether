package app.tether.phone.ui.screen

import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.Surface
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import app.tether.phone.R
import app.tether.phone.screen.PcScreen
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
}

data class PaneUi(
    val screen: ScreenUi,
    val quality: Quality,
    /** Mobile data: nothing starts before this is tapped. */
    val waiting: Boolean = false,
    /** The display scale of the screen shown, when the PC lets it be changed. */
    val scale: ScreenScale? = null,
)

/** A place to draw on has come ([here]) or gone. */
fun interface OnSurface {
    fun changed(surface: Surface, here: Boolean)
}

/**
 * The small picture of the PC above the touchpad, in the screen's own shape, and the
 * row of its choices.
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
) {
    val colors = LocalColors.current
    val info = ui.screen.info
    val shape = if (info == null) 16f / 9f else info.width.toFloat() / info.height
    BoxWithConstraints(modifier.fillMaxWidth()) {
    // Short of room (the phone's keyboard is up): the picture alone.
    val roomy = maxHeight >= 180.dp
    Column {
        BoxWithConstraints(Modifier.weight(1f, fill = false).fillMaxWidth(), Alignment.Center) {
            // As wide as the phone; a screen on its side is no taller than a wide one.
            val tallest = minOf(maxWidth * 9 / 16, maxHeight)
            val width = minOf(maxWidth, tallest * shape)
            val frame = RoundedCornerShape(14.dp)
            val message = if (ui.waiting) "Tap to show the screen. It uses mobile data." to true
            else words(ui.screen.phase)
            Box(
                Modifier
                    .width(width)
                    .height(width / shape)
                    .clip(frame)
                    .background(colors.card)
                    .border(1.dp, colors.line, frame)
                    .testTag("preview")
                    .semantics { contentDescription = "The PC's screen" },
                Alignment.Center,
            ) {
                if (!ui.waiting) {
                    Picture(onSurface)
                    Pointer(ui.screen.pointer)
                }
                if (message == null) {
                    Box(
                        Modifier
                            .align(Alignment.BottomEnd)
                            .padding(8.dp)
                            .size(44.dp)
                            .clip(RoundedCornerShape(12.dp))
                            .background(SHADE)
                            .clickable(role = Role.Button, onClick = fullScreen)
                            .semantics { contentDescription = "Full screen" },
                        Alignment.Center,
                    ) { Glyph(R.drawable.ic_fullscreen, 22.dp, Color.White) }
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
                }
            }
        }
        if (roomy) {
            Row(Modifier.fillMaxWidth().padding(top = 8.dp), Arrangement.spacedBy(6.dp)) {
                val scale = ui.scale
                if (scale?.undo != null) {
                    // A new scale is on trial, wherever it was chosen.
                    Chip("Keep ${scale.percent}%", "Keep the new display scale", Modifier.weight(1f)) {
                        run(Command.KeepScale)
                    }
                    Chip("Back to ${scale.undo}%", "Go back to the old display scale", Modifier.weight(1f)) {
                        run(Command.SetScale(scale.x, scale.y, scale.undo))
                    }
                } else {
                    Chip(ui.quality.label, "Preview settings", Modifier.weight(1f), settings)
                    if (scale != null) {
                        Chip("Scale ${scale.percent}%", "PC display scale", Modifier.weight(1f), settings)
                    }
                }
            }
        }
    }
    }
}

/** Behind a button that lies on the picture. */
internal val SHADE = Color(0x99000000)

@Composable
private fun Chip(label: String, description: String, modifier: Modifier, onClick: () -> Unit) {
    val colors = LocalColors.current
    Box(
        modifier
            .height(40.dp)
            .clip(RoundedCornerShape(12.dp))
            .background(colors.card)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description },
        Alignment.Center,
    ) { TextUpTo { Label(label, inter(13f, 700), lines = 1) } }
}

@Composable
internal fun Picture(onSurface: OnSurface) {
    val view = LocalView.current
    // Watching is not touching: the phone's screen stays on meanwhile.
    DisposableEffect(view) {
        view.keepScreenOn = true
        onDispose { view.keepScreenOn = false }
    }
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
        Modifier.fillMaxSize(),
    )
}

/** An arrow where the PC's pointer is: it is sent apart from the video. */
@Composable
internal fun Pointer(at: Pair<Float, Float>?) {
    if (at == null) return
    Canvas(Modifier.fillMaxSize()) {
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

/** Resolution, frame rate, what they may use, and which screen is shown. */
@Composable
fun PreviewSettingsSheet(
    quality: Quality,
    metered: Boolean,
    screens: List<PcScreen>,
    shown: Int?,
    onQuality: (Quality) -> Unit,
    onScreen: (Int) -> Unit,
    onDismiss: () -> Unit,
    scale: ScreenScale? = null,
    run: (Command) -> Unit = {},
) {
    Sheet(onDismiss) { PreviewSettings(quality, metered, screens, shown, onQuality, onScreen, scale, run) }
}

@Composable
fun PreviewSettings(
    quality: Quality,
    metered: Boolean,
    screens: List<PcScreen>,
    shown: Int?,
    onQuality: (Quality) -> Unit,
    onScreen: (Int) -> Unit,
    scale: ScreenScale? = null,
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
    choices(Quality.HEIGHTS, quality.height, { "${it}p" }) { onQuality(quality.copy(height = it)) }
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
    if (screens.size > 1) {
        heading("Screen shown")
        // Three fit in a row with their names.
        screens.chunked(3).forEach { row ->
            Box(Modifier.padding(bottom = 6.dp)) {
                choices(row, row.firstOrNull { it.id == shown }, PcScreen::name) { onScreen(it.id) }
            }
        }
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
            Label(
                "Windows suggests ${scale.recommended}%. It changes how large things look on the PC; " +
                    "some open apps look blurry until restarted.",
                inter(12f, 450, 1.4f), color = colors.muted,
            )
        }
    }
}
