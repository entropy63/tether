package app.tether.phone.ui.home

import androidx.compose.animation.core.animate
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.geometry.Offset
import kotlin.math.roundToInt

/** A finger this near an edge has the page go on by itself, this fast. In dp, and dp a second; as on "Arrange". */
private const val EDGE = 40f
private const val SPEED = 480f

/** What is left free around a box that the page goes to, in dp. */
private const val AROUND = 16f

/** Where a box stands, and its way there. In pixels; x counts from the side a line of text begins. */
@Stable
internal class Standing {
    private var target by mutableStateOf<Offset?>(null)
    private var from = Offset.Zero
    /** How much of the way is left. */
    private var left by mutableFloatStateOf(0f)

    /** Goes up with each new way. */
    var ways by mutableIntStateOf(0)
        private set

    val now: Offset get() = target?.let { it + (from - it) * left } ?: Offset.Zero

    /** From where it is to [to]. The first place it has at once. Called as the boxes are laid out. */
    fun goTo(to: Offset) = Snapshot.withoutReadObservation {
        if (target == to) return@withoutReadObservation
        if (target != null) begin(now)
        target = to
    }

    /** It was let go at [at]. */
    fun begin(at: Offset) {
        from = at
        left = 1f
        ways++
    }

    /** Taken away: put back, it does not come from there. */
    fun forget() {
        target = null
        left = 0f
    }

    suspend fun go() {
        if (left > 0f) animate(left, 0f) { value, _ -> left = value }
    }
}

/**
 * The arrangement and what a finger does to it. All in pixels but for what is said to be dp.
 * What changes with each move of a finger is read only where the boxes are laid out.
 */
@Stable
internal class HomeArranging(
    layout: HomeLayout,
    sight: Sight,
    private val scroll: ScrollState,
    private val density: Float,
    private val rtl: Boolean,
    /** Every change, at once. */
    private val save: (HomeLayout) -> Unit,
) {
    var draft by mutableStateOf(layout)
        private set
    /** The PC may come and go meanwhile. */
    var sight by mutableStateOf(sight)

    val gap = GAP.value * density
    var width by mutableFloatStateOf(0f)
    /** What stands above the boxes on the page. */
    var above by mutableFloatStateOf(0f)
    private val heights = mutableStateMapOf<HomeBox, Float>()
    private val room get() = Room(width, gap) { heights[it] ?: 0f }
    val standing = HomeBox.entries.associateWith { Standing() }

    fun measured(box: HomeBox, height: Float) = Snapshot.withoutReadObservation {
        if (heights[box] != height) heights[box] = height
    }

    /** The box a finger has lifted. */
    var lifted by mutableStateOf<HomeBox?>(null)
        private set
    /** The one it lifted last lies over the others until it is in its place. */
    var over by mutableStateOf<HomeBox?>(null)
        private set

    /** Where the finger is from where it began, and what was there: the box, the finger in it, and the page. */
    private var finger by mutableStateOf(Offset.Zero)
    private var start = Offset.Zero
    private var grab = 0f
    private var from = 0

    /** How it would stand if the finger let go now. */
    val layout by derivedStateOf {
        val box = lifted
        if (box == null || box !in draft.seen(draft.columnOf(box), this.sight)) draft
        else liftedAt().let { draft.landed(box, it.x, it.y, room, this.sight) }
    }

    /** Where the lifted box is: the page may have gone on under it. */
    fun liftedAt(): Offset = start + finger + Offset(0f, (scroll.value - from).toFloat())

    /** Which way the page has to go on: -1, 0 or 1. */
    val pull by derivedStateOf {
        if (lifted == null) return@derivedStateOf 0
        val at = start.y + grab + above - from + finger.y
        when {
            finger.y < 0 && at < EDGE * density -> -1
            finger.y > 0 && at > scroll.viewportSize - EDGE * density -> 1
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

    /** One finger at a time: false for another one. [at]: how far down in the box it is, `null` for its middle. */
    fun lift(box: HomeBox, at: Float?): Boolean {
        if (lifted != null) return false
        finger = Offset.Zero
        start = standing.getValue(box).now
        grab = at ?: ((heights[box] ?: 0f) / 2)
        from = scroll.value
        over = box
        lifted = box
        return true
    }

    fun drag(by: Offset) {
        finger += if (rtl) Offset(-by.x, by.y) else by
    }

    fun drop() {
        val box = lifted ?: return
        standing.getValue(box).begin(liftedAt())
        // What the gap shows is what is kept.
        val now = layout
        lifted = null
        change(now)
    }

    private fun change(to: HomeLayout) {
        if (to == draft) return
        draft = to
        save(to)
    }

    /** The box the page is to show, as it may have gone out of sight; and a number for each time. */
    var show by mutableStateOf<Pair<HomeBox, Int>?>(null)
        private set

    private fun changeAndShow(box: HomeBox, to: HomeLayout) {
        if (lifted != null) return
        change(to)
        show = box to (show?.second ?: 0) + 1
    }

    fun canMove(box: HomeBox, by: Int) = draft.moved(box, by, sight) != null

    fun move(box: HomeBox, by: Int): Boolean {
        val to = draft.moved(box, by, sight) ?: return false
        changeAndShow(box, to)
        return true
    }

    fun moveAcross(box: HomeBox) = changeAndShow(box, draft.movedAcross(box, sight))

    fun putBack(box: HomeBox) = changeAndShow(box, draft.putBack(box))

    fun resize(box: HomeBox, wide: Boolean) {
        if (lifted == null) change(draft.resized(box, wide))
    }

    fun remove(box: HomeBox) {
        if (lifted == null) change(draft.removed(box))
    }

    fun replace(layout: HomeLayout) {
        if (lifted == null) change(layout)
    }

    suspend fun showIt() {
        val box = show?.first ?: return
        // Once it is laid out where it is now.
        withFrameNanos { }
        withFrameNanos { }
        val at = room.places(draft, sight)[box] ?: return
        val (top, bottom) = (above + at.y - AROUND * density) to (above + at.y + at.height + AROUND * density)
        when {
            top < scroll.value -> scroll.animateScrollTo(top.roundToInt())
            bottom > scroll.value + scroll.viewportSize ->
                scroll.animateScrollTo(minOf(top, bottom - scroll.viewportSize).roundToInt())
        }
    }
}
