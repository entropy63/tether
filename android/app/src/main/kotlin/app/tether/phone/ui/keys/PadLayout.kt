package app.tether.phone.ui.keys

/**
 * The rows of "Keys", in the order of the design. [label] is for screen readers;
 * [height] in dp, the touch area has its own.
 */
enum class PadRow(val id: String, val label: String, val height: Float) {
    Pad("pad", "Touch area", 0f),
    Clicks("clicks", "Left and right click", 56f),
    Modifiers("modifiers", "Ctrl, Win, Alt and Shift", 50f),
    Keys("keys", "Start, Esc, Tab, Enter and Delete", 46f),
    Keyboard("keyboard", "Keyboard button", 56f),
}

/** Where the scroll strip is on the touch area. */
enum class Strip(val id: String) { Left("left"), Right("right"), Off("off") }

/** The rows that fit, and how high the touch area is, in dp. */
class Fitted(val rows: List<PadRow>, val pad: Float)

fun gap(above: PadRow, below: PadRow): Float =
    if (setOf(above, below) == setOf(PadRow.Modifiers, PadRow.Keys)) 8f else 10f

/** What [rows] take one under the other, with a [gap] after each. */
fun stacked(rows: List<PadRow>, gap: Float, height: (PadRow) -> Float): Float =
    rows.fold(0f) { sum, each -> sum + height(each) + gap }

/**
 * The place where [row] lands when it is let go [by] below (or above) where it was. It
 * changes places with a neighbour once its upper edge has passed that one's middle, so a
 * high row need not be dragged further than a low one.
 */
fun landing(order: List<PadRow>, row: PadRow, by: Float, gap: Float, height: (PadRow) -> Float): Int {
    val top = stacked(order.takeWhile { it != row }, gap, height) + by
    var at = 0f
    return (order - row).count { other ->
        val middle = at + height(other) / 2
        at += height(other) + gap
        middle < top
    }
}

/** How the person has arranged the rows. Everything is in dp. */
data class PadLayout(
    val order: List<PadRow> = PadRow.entries,
    val hidden: Set<PadRow> = emptySet(),
    /** `null`: the design's. */
    val padHeight: Int? = null,
    val strip: Strip = Strip.Right,
) {
    val visible get() = order.filter { it !in hidden }

    /**
     * The rows there are. With the phone's keyboard up ([typing]) the button that hides it is a small key
     * at the end of the row that [carrier] names, and has a row of its own only if there is no other.
     */
    fun shown(typing: Boolean): List<PadRow> = when {
        !typing -> visible
        carrier(visible) != null -> visible - PadRow.Keyboard
        else -> order.filter { it == PadRow.Pad || it == PadRow.Keyboard }
    }

    /** Those of them that come before the picture of the PC. */
    fun first(typing: Boolean): List<PadRow> {
        val rows = shown(typing)
        return if (typing && carrier(rows) != PadRow.Clicks) rows - PadRow.Clicks else rows
    }

    /** Which of [rows] ends with the key that hides the phone's keyboard: the last one of keys, else the click buttons. */
    fun carrier(rows: List<PadRow>): PadRow? =
        rows.lastOrNull { it == PadRow.Modifiers || it == PadRow.Keys } ?: PadRow.Clicks.takeIf { it in rows }

    /**
     * The rows beside the touch area when the phone lies down. They scroll there: while [typing] the one
     * with the key that hides the phone's keyboard is the first, so that it is never cut off.
     */
    fun side(typing: Boolean = false): List<PadRow> {
        val rows = (if (order == PadRow.entries) LYING else order).filter { it != PadRow.Pad && it in shown(typing) }
        val first = if (typing) carrier(shown(true)) else null
        return if (first == null) rows else listOf(first) + (rows - first)
    }

    /** What [rows] take, without the touch area itself. */
    fun under(rows: List<PadRow>, typing: Boolean = false): Float =
        rows.sumOf { (if (typing && it == PadRow.Keyboard) HIDE_BAR else it.height).toDouble() }.toFloat() +
            rows.zipWithNext { a, b -> gap(a, b) }.sum()

    /**
     * What to show in [room]: the touch area gives way first, down to [least], then rows go.
     *
     * With the phone's keyboard up and the picture of the PC on, room goes in this order: the rows of keys
     * and [SMALLEST] for the area, the picture until it is as wide as the phone, the area until it has
     * [LEAST_HEIGHT], the click buttons, and the rest to the area. The page gives the picture its part
     * ([first]); the others follow here, with [LEAST_HEIGHT] as [least].
     */
    fun fit(room: Float, least: Float = ROOMY, typing: Boolean = false): Fitted {
        val wanted = (padHeight ?: DEFAULT_HEIGHT).toFloat()
        var rows = shown(typing)
        // A tap on the area clicks too, so the click buttons go first. A shortcut is
        // typed with the keyboard up, so its toggles stay the longest.
        for ((next, kept) in listOf(PadRow.Clicks to least, PadRow.Keys to SMALLEST, PadRow.Modifiers to SMALLEST)) {
            // The way to hide the keyboard does not go with them.
            val last = typing && carrier(rows - next) == null
            if (room - under(rows, typing) < kept && !last) rows = rows - next
        }
        return Fitted(rows, minOf(wanted, room - under(rows, typing)).coerceAtLeast(0f))
    }

    /** The highest the touch area can be made in [room]. */
    fun most(room: Float): Int = (room - under(visible)).toInt().coerceAtLeast(LEAST_HEIGHT)

    fun moved(row: PadRow, by: Int): PadLayout {
        val from = order.indexOf(row)
        val to = from + by
        if (to !in order.indices) return this
        return copy(order = order.toMutableList().apply { add(to, removeAt(from)) })
    }

    fun encode(): List<String> = listOf(
        order.joinToString(",") { it.id }, hidden.joinToString(",") { it.id }, padHeight?.toString().orEmpty(), strip.id,
    )

    companion object {
        const val DEFAULT_HEIGHT = 330
        const val LEAST_HEIGHT = 160
        /** More than any phone has. */
        private const val MOST_HEIGHT = 2_000
        /** With less than this for the touch area, rows go. */
        const val ROOMY = 96f
        /** The least that can be used. It gives way down to this for the picture of the PC. */
        const val SMALLEST = 56f
        /** The button that hides the phone's keyboard, when no row is there to end with it. */
        const val HIDE_BAR = 40f
        private val LYING = listOf(PadRow.Keyboard, PadRow.Modifiers, PadRow.Keys, PadRow.Clicks)

        private fun rows(text: String?) =
            text.orEmpty().split(',').mapNotNull { id -> PadRow.entries.firstOrNull { it.id == id } }.distinct()

        /** From what was stored, whatever it is. */
        fun of(order: String?, hidden: String?, height: Int?, strip: String?): PadLayout {
            val all = rows(order).toMutableList()
            PadRow.entries.forEachIndexed { i, row ->
                if (row !in all) all.add(if (i == 0) 0 else all.indexOf(PadRow.entries[i - 1]) + 1, row)
            }
            return PadLayout(
                all,
                rows(hidden).toSet() - PadRow.Pad,
                height?.coerceIn(LEAST_HEIGHT, MOST_HEIGHT),
                Strip.entries.firstOrNull { it.id == strip } ?: Strip.Right,
            )
        }

        fun decode(from: List<String>) = of(from[0], from[1], from[2].toIntOrNull(), from[3])
    }
}
