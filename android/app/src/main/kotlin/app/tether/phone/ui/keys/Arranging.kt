package app.tether.phone.ui.keys

import androidx.compose.animation.core.animate
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import kotlin.math.roundToInt

/** Between two rows, in dp. */
internal const val GAP = 10f

/** How far the bar to resize with reaches under the touch area, in dp. */
internal const val BAR_BELOW = 13f

/** A grip this near an edge has the list go on by itself, this fast. In dp, and dp a second. */
private const val EDGE = 40f
private const val SPEED = 480f

/**
 * The draft and what a finger does to it. All in dp but for what is said to be pixels.
 * What changes with each move of a finger is read only where the rows are laid out.
 */
@Stable
internal class Arranging(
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

    /** Where that is between the lowest and the highest it can be, in percent. */
    val padPercent: Int
        get() {
            val span = draft.most(room) - PadLayout.LEAST_HEIGHT
            return if (span == 0) 100 else ((padHeight - PadLayout.LEAST_HEIGHT) * 100f / span).roundToInt()
        }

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
        stacked(of.takeWhile { it != row }, GAP, ::height)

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
