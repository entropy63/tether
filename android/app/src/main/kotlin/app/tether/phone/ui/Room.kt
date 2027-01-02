package app.tether.phone.ui

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalWithComputedDefaultOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlin.math.abs

/**
 * What the window has room for: the one rule by which the bar and every page arrange themselves. It goes by
 * the window and not by the device, so half of a tablet is like a phone. See [LocalRoom].
 */
data class Room(
    /** The window is wider than high: the tabs stand at its side, and not below. */
    val rail: Boolean,
    /** There is little height, as on a phone lying down: one part of a page and not two above each other. */
    val low: Boolean,
    /** A page has room for two columns, or for a list with what is open beside it. */
    val two: Boolean,
) {
    val upright get() = !rail

    companion object {
        /** For a window of [size]; [was] is where the bar was before, `null` for the first window. */
        fun of(size: DpSize, was: Boolean? = null): Room {
            val rail = rail(size.width.value, size.height.value, was)
            return Room(
                rail,
                low = size.height < LOW,
                two = size.width - PAGE_EDGE * 2 - (if (rail) SIDE_BAR else 0.dp) >= TWO_COLUMNS,
            )
        }

        /** Nearly square, the bar stays where it was: it changes over when the other side is a tenth longer. */
        private fun rail(wide: Float, high: Float, was: Boolean?) = when {
            wide < NARROW.value -> false
            wide >= high * SLACK -> true
            high >= wide * SLACK -> false
            else -> was ?: (wide >= high)
        }
    }
}

/** The bar at the side with the room around it, see [SideBar]. */
internal val SIDE_BAR = 92.dp

/** What a page leaves free to its left and right. */
internal val PAGE_EDGE = 14.dp

/** A page at least this wide, without its edges, has two columns. */
private val TWO_COLUMNS = 640.dp
private val LOW = 480.dp

/** Beside a bar, a narrower window would leave the page less than a phone has: a phone that shares its screen. */
private val NARROW = 480.dp
private const val SLACK = 1.1f

/** How long a size stays the same before it counts: the line between two apps may still be pulled. */
private const val RESTS_MS = 150L

/** Keeps the [Room] of a window whose size changes, and changes it only when the size [rests]. */
internal class RoomKeeper(size: DpSize, was: Boolean?) {
    private var size = size
    private var room by mutableStateOf(Room.of(size, was))

    /** What to go by while the window is [now] so large. */
    fun at(now: DpSize): Room = if (now != size && atOnce(now)) Room.of(now, room.rail) else room

    /** The window was turned, its sides have changed places: it stays so, and need not rest first. */
    fun atOnce(now: DpSize): Boolean {
        val about = maxOf(size.width, size.height) * 0.05f
        return near(now.width, size.height, about) && near(now.height, size.width, about)
    }

    private fun near(a: Dp, b: Dp, about: Dp) = abs(a.value - b.value) <= about.value

    fun rests(now: DpSize) {
        if (now == size) return
        room = Room.of(now, room.rail)
        size = now
    }

    suspend fun change(now: DpSize) {
        if (now == size) return
        if (!atOnce(now)) delay(RESTS_MS)
        rests(now)
    }

    val rail get() = room.rail
}

private fun Density.sizeOf(window: IntSize) = DpSize(window.width.toDp(), window.height.toDp())

/**
 * The room of the app's window. Compose looks at it again only when the window changes; while nothing changes
 * nothing runs. Made once, at the root of the app, and given down as [LocalRoom].
 */
@Composable
internal fun rememberRoom(): Room {
    val now = with(LocalDensity.current) { sizeOf(LocalWindowInfo.current.containerSize) }
    // Where the bar was is kept for a window that is nearly square when the app comes back.
    val keeper = rememberSaveable(saver = Saver({ it.rail }, { RoomKeeper(now, it) })) { RoomKeeper(now, null) }
    LaunchedEffect(now) { keeper.change(now) }
    return keeper.at(now)
}

/**
 * The [Room] of the app's window: how a page asks for its arrangement. Also in a sheet or a dialog it is that
 * of the app. What is shown without the app around it, as in a test, goes by the size of its own window.
 */
val LocalRoom = compositionLocalWithComputedDefaultOf {
    val window = LocalWindowInfo.currentValue.containerSize
    Room.of(with(LocalDensity.currentValue) { sizeOf(window) })
}

/** For a page with no arrangement for a wide window: one column in the middle, as wide as can still be read well. */
internal fun Modifier.oneColumn() =
    fillMaxSize().wrapContentWidth(Alignment.CenterHorizontally).widthIn(max = TWO_COLUMNS + PAGE_EDGE * 2)
