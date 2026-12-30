package app.tether.phone.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.unit.dp
import app.tether.phone.ui.theme.LocalColors
import kotlin.math.roundToInt

/**
 * The design's slider: an 8 dp track and a white knob. The volume is sent once,
 * when the finger lifts. Without a volume (PC out of reach) only the track shows.
 */
@Composable
fun VolumeSlider(
    volume: Int?,
    enabled: Boolean,
    description: String = "Volume",
    /** Another value means: show [volume] again, even if it is the same as before. */
    heard: Any? = null,
    onSet: (Int) -> Unit,
) = ColoredSlider(volume, enabled, description, heard, LocalColors.current.raise, LocalColors.current.accent, onSet)

/** [VolumeSlider] in other colours, for one that lies on a picture. */
@Composable
fun ColoredSlider(
    volume: Int?,
    enabled: Boolean,
    description: String,
    heard: Any?,
    track: Color,
    fill: Color,
    onSet: (Int) -> Unit,
) {
    val live = enabled && volume != null
    val send by rememberUpdatedState(onSet)
    var moved by remember { mutableStateOf(false) }
    var held by remember { mutableFloatStateOf(0f) }
    var dragging by remember { mutableStateOf(false) }
    // Keep showing where the finger is, and where it left it until the PC says otherwise.
    LaunchedEffect(volume, heard) { if (!dragging) moved = false }
    val fraction = if (moved) held else (volume ?: 0) / 100f

    fun set(to: Float) {
        moved = true
        held = to.coerceIn(0f, 1f)
    }

    fun done() = send((held * 100).roundToInt())

    var width by remember { mutableFloatStateOf(1f) }
    val drag = rememberDraggableState { delta -> set(held + delta / width) }
    BoxWithConstraints(
        Modifier
            .fillMaxWidth()
            .height(36.dp)
            .semantics {
                contentDescription = description
                if (live) {
                    progressBarRangeInfo = ProgressBarRangeInfo(fraction * 100, 0f..100f)
                    setProgress { target ->
                        set(target / 100)
                        done()
                        true
                    }
                } else {
                    disabled()
                }
            }
            .pointerInput(live) {
                if (!live) return@pointerInput
                detectTapGestures { at ->
                    set(at.x / size.width)
                    done()
                }
            }
            .draggable(
                state = drag,
                orientation = Orientation.Horizontal,
                enabled = live,
                onDragStarted = { at ->
                    dragging = true
                    set(at.x / width)
                },
                onDragStopped = {
                    dragging = false
                    done()
                },
            ),
        contentAlignment = Alignment.CenterStart,
    ) {
        width = constraints.maxWidth.toFloat().coerceAtLeast(1f)
        Box(Modifier.fillMaxWidth().height(8.dp).clip(CircleShape).background(track)) {
            if (live) Box(Modifier.fillMaxWidth(fraction).fillMaxHeight().background(fill))
        }
        if (live) {
            Box(
                Modifier
                    .offset(x = maxWidth * fraction - 10.dp)
                    .size(20.dp)
                    .shadow(3.dp, CircleShape)
                    .background(Color.White, CircleShape),
            )
        }
    }
}
