package app.tether.phone.ui.screen

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.tether.phone.ui.Label
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.theme.inter
import kotlin.math.abs
import kotlin.math.roundToInt

/**
 * How far the small preview is zoomed in. Only the phone knows of it: nothing is sent to the PC.
 * It lives as long as the preview is on, so also while the picture starts again.
 */
@Stable
class PreviewZoom {
    internal var part by mutableStateOf(PicturePart())
        private set

    /** In tenths, as it is said. It changes far less often than [part]. */
    internal val tenths by derivedStateOf { (part.scale * 10).roundToInt() }

    /** There is a finger on the preview: it has the say, not the PC's pointer. */
    private var held = false

    /** The PC's screen in the picture, and its width by its height. */
    private var screen: Int? = null
    private var shape = 0f

    internal fun whole() {
        part = PicturePart()
    }

    /** This is in the picture now. Another screen, or one of another shape, begins whole. */
    internal fun shows(screen: Int, shape: Float) {
        // The same screen in another resolution is a pixel wider or narrower.
        val same = screen == this.screen && abs(shape / this.shape - 1) < 0.01f
        if (!same && this.screen != null) whole()
        this.screen = screen
        this.shape = shape
    }

    internal fun pointerWentTo(x: Float, y: Float) {
        if (!held) part = part.following(x, y)
    }

    /**
     * Two fingers enlarge the picture and move it, one moves it once it is enlarged. What one
     * finger does on the whole picture is left alone.
     */
    internal suspend fun fingers(on: PointerInputScope) = with(on) {
        try {
            awaitPointerEventScope {
                /** How far one finger went before it counts: a tap on the label moves nothing. */
                var went = Offset.Zero
                var moves = false
                while (true) {
                    val event = awaitPointerEvent()
                    // One that has just come or gone moves nothing.
                    val here = event.changes.count { it.pressed && it.previousPressed }
                    if (here > 1) {
                        moves = true
                    } else if (here == 1 && !moves && part.scale > 1f) {
                        went += event.calculatePan()
                        moves = went.getDistance() > viewConfiguration.touchSlop
                    }
                    if (here > 0 && moves) {
                        val from = event.calculateCentroid(useCurrent = false)
                        val to = event.calculateCentroid()
                        part = part.pinched(
                            from.x / size.width, from.y / size.height, to.x / size.width, to.y / size.height,
                            event.calculateZoom(),
                        )
                        event.changes.forEach { it.consume() }
                    }
                    held = event.changes.any { it.pressed }
                    if (!held) {
                        went = Offset.Zero
                        moves = false
                        settle()
                    }
                }
            }
        } finally {
            held = false
            settle()
        }
    }

    /** So little that it says 1.0 is no zoom. */
    private fun settle() {
        if (tenths <= 10) whole()
    }
}

/**
 * What is in it is as large as [zoom] says. The surface of a video only gets another place and
 * scale from this, from Android's own drawing thread, and keeps its size: laid out larger it
 * would get new buffers with every move of a finger.
 */
internal fun Modifier.enlarged(zoom: PreviewZoom) = graphicsLayer {
    val part = zoom.part
    transformOrigin = TransformOrigin(0f, 0f)
    scaleX = part.scale
    scaleY = part.scale
    translationX = -part.left * part.scale * size.width
    translationY = -part.top * part.scale * size.height
}

/** While the picture is enlarged it goes along with the PC's pointer. */
@Composable
internal fun FollowPointer(zoom: PreviewZoom, pointer: () -> Pair<Float, Float>?) {
    if (zoom.tenths <= 10) return
    val current by rememberUpdatedState(pointer)
    LaunchedEffect(zoom) {
        // Where it already is moves nothing: only its next move does.
        var last = current()
        snapshotFlow { current() }.collect { at ->
            if (at == null || at == last) return@collect
            last = at
            zoom.pointerWentTo(at.first, at.second)
        }
    }
}

/** How far it is zoomed in, on the picture; a tap shows the whole of it again. */
@Composable
internal fun ZoomLabel(zoom: PreviewZoom, modifier: Modifier) {
    val tenths = zoom.tenths
    if (tenths <= 10) return
    val times = "${tenths / 10}.${tenths % 10}"
    Box(
        modifier
            .defaultMinSize(48.dp, 48.dp)
            .clickable(role = Role.Button, onClick = zoom::whole)
            .semantics { contentDescription = "Zoom $times times. Show the whole screen" }
            .padding(6.dp),
    ) {
        Box(Modifier.clip(RoundedCornerShape(8.dp)).background(SHADE).padding(horizontal = 7.dp, vertical = 4.dp)) {
            TextUpTo { Label("$times×", inter(12.5f, 700), color = Color.White, lines = 1) }
        }
    }
}
