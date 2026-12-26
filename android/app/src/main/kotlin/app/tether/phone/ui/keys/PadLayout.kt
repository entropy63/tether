package app.tether.phone.ui.keys

/**
 * The rows of "Keys & mouse", in the order of the design. [label] is for screen readers;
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

    /** The rows beside the touch area when the phone lies down. */
    fun side(): List<PadRow> =
        (if (order == PadRow.entries) LYING else order).filter { it != PadRow.Pad && it !in hidden }

    /** What [rows] take, without the touch area itself. */
    fun under(rows: List<PadRow>): Float =
        rows.sumOf { it.height.toDouble() }.toFloat() + rows.zipWithNext { a, b -> gap(a, b) }.sum()

    /** What to show in [room]: the touch area gives way first, down to [least], then rows go. */
    fun fit(room: Float, least: Float = ROOMY): Fitted {
        val wanted = (padHeight ?: DEFAULT_HEIGHT).toFloat()
        var rows = visible
        if (room - under(rows) >= least) return Fitted(rows, minOf(wanted, room - under(rows)))
        // A tap on the area clicks too, so the click buttons go first. A shortcut is
        // typed with the keyboard up, so its toggles stay the longest.
        rows = rows - PadRow.Clicks
        for (next in listOf(PadRow.Keys, PadRow.Modifiers)) {
            if (room - under(rows) < SMALLEST) rows = rows - next
        }
        return Fitted(rows, minOf(wanted, room - under(rows)).coerceAtLeast(0f))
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
