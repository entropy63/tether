package app.tether.phone.ui.screen

/**
 * The part of the PC's picture that the small preview shows: [scale] times as large, with
 * [left] and [top] of the picture at the edges of its box. All places are shares, 0 to 1, of the
 * picture or of the box, so they hold for a box of any size. The picture always covers its box.
 */
internal data class PicturePart(val scale: Float = 1f, val left: Float = 0f, val top: Float = 0f) {
    /**
     * The middle of the fingers went over the box from [fromX], [fromY] to [toX], [toY], and
     * they are [times] as far apart. What was between them still is.
     */
    fun pinched(fromX: Float, fromY: Float, toX: Float, toY: Float, times: Float): PicturePart {
        val larger = (scale * times).coerceIn(1f, MOST)
        return at(larger, left + fromX / scale - toX / larger, top + fromY / scale - toY / larger)
    }

    /** A finger took the picture this far over the box. */
    fun moved(x: Float, y: Float): PicturePart = at(scale, left - x / scale, top - y / scale)

    /** No further than needed for the PC's pointer at [x], [y] of the picture to be well inside. */
    fun following(x: Float, y: Float): PicturePart {
        if (scale == 1f) return this
        return at(scale, near(left, x), near(top, y))
    }

    private fun near(from: Float, at: Float): Float {
        val shown = 1 / scale
        val edge = EDGE * shown
        return from.coerceIn(at + edge - shown, at - edge)
    }

    /** Where in the box, or beside it, the place [at] of the picture is. */
    fun place(at: Pair<Float, Float>): Pair<Float, Float> =
        if (scale == 1f) at else (at.first - left) * scale to (at.second - top) * scale

    private fun at(scale: Float, left: Float, top: Float): PicturePart {
        val most = 1 - 1 / scale
        return PicturePart(scale, left.coerceIn(0f, most), top.coerceIn(0f, most))
    }

    companion object {
        /** As large as it gets. */
        const val MOST = 5f
        /** So much of the box, at each side, is too near its edge for the pointer. */
        const val EDGE = 0.12f
    }
}
