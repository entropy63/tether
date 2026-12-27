package app.tether.phone.ui.screen

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import kotlin.math.roundToInt

/*
 * Where the PC's picture is in full screen. One axis at a time: `view` is what the phone
 * has, `picture` what the picture takes, `at` where the picture begins (nought or less
 * when it is the longer one), `pointer` a part of the picture from 0 to 1.
 */

/** The pointer is kept this part of the view away from an edge. */
private const val MARGIN = 0.15f

/** All of the picture in the view, or no bar beside it. [shape] is width by height. */
fun pictureSize(viewWidth: Float, viewHeight: Float, shape: Float, fill: Boolean): Pair<Float, Float> {
    val width = if (fill) maxOf(viewWidth, viewHeight * shape) else minOf(viewWidth, viewHeight * shape)
    return width to width / shape
}

/** [at], but with no bar where there is picture left, and in the middle where there is not. */
fun within(at: Float, view: Float, picture: Float): Float =
    if (picture <= view) (view - picture) / 2 else at.coerceIn(view - picture, 0f)

fun startAt(view: Float, picture: Float, pointer: Float?): Float =
    within(view / 2 - (pointer ?: 0.5f) * picture, view, picture)

/** Slide just enough to keep the pointer clear of the edges of the view. */
fun follow(at: Float, view: Float, picture: Float, pointer: Float): Float {
    val margin = view * MARGIN
    val seen = at + pointer * picture
    return within(at + seen.coerceIn(margin, view - margin) - seen, view, picture)
}

/**
 * Whether the buttons in the upper corner lie on the picture and not on a bar. They reach
 * [side] into [view] from its edge and [down] from the top. Sliding changes nothing in it:
 * a picture that can be slid has no bar there.
 */
internal fun onPicture(view: Size, shape: Float, fill: Boolean, side: Float, down: Float): Boolean {
    val (width, height) = pictureSize(view.width, view.height, shape, fill)
    return startAt(view.width, width, null) < side && startAt(view.height, height, null) < down
}

/**
 * How far the picture is slid. It is asked while the picture is placed: so it moves in the
 * same frame as the pointer, and nothing is composed or measured for it. Asking twice
 * gives the same answer.
 */
internal class Slide {
    private val across = Along()
    private val down = Along()
    private var begun = false

    /** All that was pushed by hand, and how much of it is done. */
    private var pushed by mutableStateOf(Offset.Zero)
    private var done = Offset.Zero

    fun by(push: Offset) {
        pushed += push
    }

    /**
     * It begins at the [pointer], wherever that is by the time a picture is [seen]. After
     * that it only [follow]s it if asked to.
     */
    fun place(
        view: IntSize,
        picture: IntSize,
        pointer: () -> Pair<Float, Float>?,
        follow: Boolean,
        seen: Boolean = true,
    ): IntOffset {
        val here = if (follow || !begun) pointer() else null
        if (!begun) {
            across.middle = here?.first
            down.middle = here?.second
            begun = seen
        }
        val kept = if (follow) here else null
        val push = pushed - done
        done = pushed
        return IntOffset(
            across.place(view.width.toFloat(), picture.width.toFloat(), kept?.first, push.x).roundToInt(),
            down.place(view.height.toFloat(), picture.height.toFloat(), kept?.second, push.y).roundToInt(),
        )
    }

    private class Along {
        /**
         * The part of the picture that belongs in the middle of the view. Kept instead of
         * the place, so that the phone's keyboard, or turning the phone, gives it back.
         */
        var middle: Float? = null

        fun place(view: Float, picture: Float, pointer: Float?, push: Float): Float {
            val stood = startAt(view, picture, middle)
            var at = within(stood + push, view, picture)
            if (pointer != null) at = follow(at, view, picture, pointer)
            if (at != stood) middle = (view / 2 - at) / picture
            return at
        }
    }
}
