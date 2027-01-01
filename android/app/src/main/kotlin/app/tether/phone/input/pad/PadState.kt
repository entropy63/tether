package app.tether.phone.input.pad

import kotlin.math.hypot
import kotlin.math.roundToInt

/** The buttons of an Xbox 360 controller, with the bits that XInput gives them. */
object PadButton {
    const val UP = 0x0001
    const val DOWN = 0x0002
    const val LEFT = 0x0004
    const val RIGHT = 0x0008
    const val START = 0x0010
    const val BACK = 0x0020
    const val L3 = 0x0040
    const val R3 = 0x0080
    const val LB = 0x0100
    const val RB = 0x0200
    const val GUIDE = 0x0400

    /** None of XInput's: the page is closed. The PC never gives it to a game. */
    const val LEAVE = 0x0800
    const val A = 0x1000
    const val B = 0x2000
    const val X = 0x4000
    const val Y = 0x8000
}

/**
 * The whole controller, as games know it: up and right are positive. On its way it is never
 * made into one of these but stays the two numbers of `Native.padSend`, so that a message
 * leaves nothing behind for the garbage collector.
 */
data class PadState(
    val buttons: Int = 0,
    val lt: Int = 0,
    val rt: Int = 0,
    val lx: Int = 0,
    val ly: Int = 0,
    val rx: Int = 0,
    val ry: Int = 0,
) {
    constructor(keys: Int, sticks: Long) : this(
        keys ushr 16, keys shr 8 and 0xFF, keys and 0xFF,
        (sticks shr 48).toShort().toInt(), (sticks shr 32).toShort().toInt(),
        (sticks shr 16).toShort().toInt(), sticks.toShort().toInt(),
    )

    val keys: Int get() = padKeys(buttons, lt, rt)
    val sticks: Long get() = padSticks(lx, ly, rx, ry)
}

fun padKeys(buttons: Int, lt: Int, rt: Int): Int = buttons shl 16 or (lt shl 8) or rt

fun padSticks(lx: Int, ly: Int, rx: Int, ry: Int): Long =
    (lx.toLong() and 0xFFFF shl 48) or (ly.toLong() and 0xFFFF shl 32) or
        (rx.toLong() and 0xFFFF shl 16) or (ry.toLong() and 0xFFFF)

/** A push of -1 to 1, right and down, as the PC wants it. */
internal fun padAxis(push: Float): Int = (push * 32_767).roundToInt().coerceIn(-32_767, 32_767)

/** By how much a push of [x] and [y] has to be made shorter to be no more than a whole one. */
internal fun withinOne(x: Float, y: Float): Float = hypot(x, y).let { if (it > 1f) 1f / it else 1f }

/** What `Native.padSend` answers; below 0 it is over. */
internal object PadAnswer {
    fun large(answer: Long) = (answer and 0xFF).toInt()
    fun small(answer: Long) = (answer shr 8 and 0xFF).toInt()
    fun notSent(answer: Long) = answer shr 48 and 1 != 0L
    fun locked(answer: Long) = answer shr 49 and 1 != 0L
}
