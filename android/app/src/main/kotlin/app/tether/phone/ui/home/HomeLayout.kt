package app.tether.phone.ui.home

import app.tether.phone.ui.ThisDevice
import kotlin.math.hypot

/** The boxes of Home. [id] is what is stored, [label] what a person reads in "Edit Home". */
enum class HomeBox(
    val id: String,
    private val said: String,
    /** It can have a whole row. Half of one every box can have. */
    val canBeWide: Boolean,
) {
    Power("power", "Power", true),
    Sound("sound", "Sound", true),
    Output("output", "Output", true),
    Projection("projection", "Projection", true),
    Lights("lights", "Lights", false),
    TvMode("tv", "TV mode", false),
    PhoneSound("phone", "%s sound", true),
    Downloads("downloads", "Downloads", true),
    Timer("timer", "Timer", true),
    Apps("apps", "Open an app", false),
    Gamepad("gamepad", "Gamepad", false);

    val label get() = said.format(ThisDevice.title)
}

/** One box in its place. Taken off Home it keeps that place, for when it is put back. */
data class Placed(val box: HomeBox, val wide: Boolean = false, val shown: Boolean = true)

/** What stands beside each other: a wide box, a small one, or two. [whole]: the one box takes all of the row. */
data class HomeRow(val boxes: List<HomeBox>, val whole: Boolean)

/** What decides how the boxes stand, besides the person. */
data class Sight(
    /** The boxes this PC has something for. The others are not shown, and keep their place. */
    val can: Set<HomeBox> = HomeBox.entries.toSet(),
    /** Very large text: half a row is too little for the long names. */
    val large: Boolean = false,
)

/** Where a box is, in the unit of whoever asks. [x] counts from the side a line of text begins. */
data class Place(val x: Float, val y: Float, val width: Float, val height: Float)

/** How the person has arranged Home: one column of boxes, or two. */
data class HomeLayout(val columns: List<List<Placed>>) {
    private val all get() = columns.flatten()

    /** Taken off Home, though the PC has something for them. */
    fun away(sight: Sight): List<HomeBox> = all.filter { !it.shown && it.box in sight.can }.map { it.box }

    fun shows(box: HomeBox): Boolean = all.first { it.box == box }.shown

    fun isWide(box: HomeBox): Boolean = all.first { it.box == box }.wide

    /** The boxes to be seen in this column, in their order. */
    fun seen(column: Int, sight: Sight): List<HomeBox> =
        columns[column].filter { it.shown && it.box in sight.can }.map { it.box }

    fun columnOf(box: HomeBox): Int = columns.indexOfFirst { of -> of.any { it.box == box } }

    /** It has the whole row, wide or not. */
    fun isAlone(box: HomeBox, sight: Sight): Boolean = rows(columnOf(box), sight).any { it.whole && box in it.boxes }

    fun rows(column: Int, sight: Sight): List<HomeRow> = rowsOf(columns[column], sight)

    private fun changed(box: HomeBox, change: (Placed) -> Placed) =
        HomeLayout(columns.map { of -> of.map { if (it.box == box) change(it) else it } })

    fun resized(box: HomeBox, wide: Boolean): HomeLayout = changed(box) { it.copy(wide = wide && box.canBeWide) }

    fun removed(box: HomeBox): HomeLayout = changed(box) { it.copy(shown = false) }

    fun putBack(box: HomeBox): HomeLayout = changed(box) { it.copy(shown = true) }

    /** [box] as the one with number [at] of those to be seen in [column]. What is not seen stays beside its neighbour. */
    private fun put(box: HomeBox, column: Int, at: Int, sight: Sight): HomeLayout {
        if (columnOf(box) == column && seen(column, sight).indexOf(box) == at) return this
        val it = all.first { it.box == box }
        val rest = columns.map { of -> of.filter { it.box != box } }
        val seen = HomeLayout(rest).seen(column, sight)
        fun index(of: HomeBox) = rest[column].indexOfFirst { it.box == of }
        val to = when {
            seen.isEmpty() -> rest[column].size
            at == 0 -> index(seen.first())
            else -> index(seen[at - 1]) + 1
        }
        return HomeLayout(rest.mapIndexed { i, of -> if (i == column) of.take(to) + it + of.drop(to) else of })
    }

    /** The numbers [box] can have in [column]: a wide one does not come between two that share a row. */
    private fun numbers(box: HomeBox, column: Int, sight: Sight): List<Int> {
        val rest = columns[column].filter { it.box != box }
        val free = if (wideNow(all.first { it.box == box }, sight)) {
            rowsOf(rest, sight).runningFold(0) { sum, row -> sum + row.boxes.size }
        } else {
            (0..HomeLayout(listOf(rest)).seen(0, sight).size).toList()
        }
        // Where it is now comes first: with nothing nearer it stays.
        val now = seen(column, sight).indexOf(box)
        return if (now < 0) free else listOf(now) + (free - now)
    }

    /** One place up (-1) or down (1) in its column; `null`: there is none. */
    fun moved(box: HomeBox, by: Int, sight: Sight): HomeLayout? {
        val column = columnOf(box)
        val now = seen(column, sight).indexOf(box)
        val numbers = numbers(box, column, sight)
        val to = if (by < 0) numbers.filter { it < now }.maxOrNull() else numbers.filter { it > now }.minOrNull()
        return to?.let { put(box, column, it, sight) }
    }

    /** Into the other of two columns, about as far down as it was. */
    fun movedAcross(box: HomeBox, sight: Sight): HomeLayout {
        val from = columnOf(box)
        val now = seen(from, sight).indexOf(box)
        val to = 1 - from
        return put(box, to, numbers(box, to, sight).filter { it <= now }.max(), sight)
    }

    /**
     * How it all stands when [box] is let go with its corner at [x] and [y]: at the nearest place
     * of the column that its middle is over. The other boxes make room; that they move under the finger
     * changes nothing, only the finger does.
     */
    fun landed(box: HomeBox, x: Float, y: Float, room: Room, sight: Sight): HomeLayout {
        val middle = x + room.widthOf(columns, box, sight) / 2
        val column = if (columns.size == 2 && middle > room.width / 2) 1 else 0
        return numbers(box, column, sight).map { put(box, column, it, sight) }.minBy { there ->
            val at = room.places(there, sight).getValue(box)
            hypot(at.x - x, at.y - y)
        }
    }

    fun encode(): String = columns.joinToString("|") { of ->
        of.joinToString(",") { (if (it.shown) "" else "-") + it.box.id + "=" + if (it.wide) "wide" else "small" }
    }

    companion object {
        /** As Home was before it could be arranged. */
        val ONE = HomeLayout(
            listOf(
                listOf(
                    Placed(HomeBox.Power, wide = true), Placed(HomeBox.Sound), Placed(HomeBox.Output),
                    Placed(HomeBox.Projection, wide = true), Placed(HomeBox.Lights), Placed(HomeBox.TvMode),
                    Placed(HomeBox.PhoneSound, wide = true), Placed(HomeBox.Downloads, wide = true),
                    Placed(HomeBox.Timer, wide = true),
                    Placed(HomeBox.Apps), Placed(HomeBox.Gamepad),
                ),
            ),
        )
        val TWO = HomeLayout(
            listOf(
                listOf(
                    Placed(HomeBox.Power, wide = true), Placed(HomeBox.Projection, wide = true),
                    Placed(HomeBox.Lights), Placed(HomeBox.TvMode), Placed(HomeBox.Timer, wide = true),
                ),
                listOf(
                    Placed(HomeBox.Sound), Placed(HomeBox.Output), Placed(HomeBox.PhoneSound, wide = true),
                    Placed(HomeBox.Downloads, wide = true), Placed(HomeBox.Apps), Placed(HomeBox.Gamepad),
                ),
            ),
        )

        private val WORD = Regex("(-?)([a-z_]+)=([a-z_]+)")

        /**
         * From what was stored, whatever it is; what makes no sense gives [usual]. A box of a newer version is
         * left out, one that is new to what was stored comes where [usual] has it, and none is there twice.
         */
        fun decode(text: String?, usual: HomeLayout): HomeLayout {
            val parts = text?.split('|') ?: return usual
            if (parts.size != usual.columns.size) return usual
            val known = mutableSetOf<HomeBox>()
            val columns = parts.map { part ->
                part.split(',').filter { it.isNotEmpty() }.mapNotNull { word ->
                    val (off, id, size) = WORD.matchEntire(word)?.destructured ?: return usual
                    val box = HomeBox.entries.firstOrNull { it.id == id }?.takeIf(known::add) ?: return@mapNotNull null
                    val wide = if (size == "wide" || size == "small") size == "wide" else usual.isWide(box)
                    Placed(box, wide && box.canBeWide, shown = off.isEmpty())
                }.toMutableList()
            }
            if (known.isEmpty()) return usual
            usual.columns.forEachIndexed { c, of ->
                of.forEachIndexed { i, new ->
                    if (known.add(new.box)) columns.add(new, c, after = of.getOrNull(i - 1)?.box)
                }
            }
            return HomeLayout(columns)
        }

        private fun List<MutableList<Placed>>.add(new: Placed, column: Int, after: HomeBox?) {
            if (after == null) {
                this[column].add(0, new)
                return
            }
            val into = first { of -> of.any { it.box == after } }
            fun index(box: HomeBox) = into.indexOfFirst { it.box == box }
            val at = index(after) + 1
            // Two that share a row stay together.
            val split = rowsOf(into, Sight()).firstOrNull {
                it.boxes.size == 2 && at > index(it.boxes[0]) && at <= index(it.boxes[1])
            }
            into.add(if (split == null) at else index(split.boxes[1]) + 1, new)
        }

        private fun wideNow(it: Placed, sight: Sight) =
            it.wide || sight.large && (it.box == HomeBox.Apps || it.box == HomeBox.Gamepad)

        private fun rowsOf(column: List<Placed>, sight: Sight): List<HomeRow> {
            val wanted = column.filter { it.shown }
            val seen = wanted.filter { it.box in sight.can }
            /** The place beside it is empty only because this PC has nothing for it: then it takes that too. */
            fun alone(it: Placed): Boolean {
                val at = wanted.indexOf(it)
                return listOfNotNull(wanted.getOrNull(at - 1), wanted.getOrNull(at + 1))
                    .any { other -> other.box !in sight.can && !wideNow(other, sight) }
            }
            return buildList {
                var i = 0
                while (i < seen.size) {
                    val one = seen[i]
                    val next = seen.getOrNull(i + 1)
                    if (!wideNow(one, sight) && next != null && !wideNow(next, sight)) {
                        add(HomeRow(listOf(one.box, next.box), whole = false))
                        i += 2
                    } else {
                        add(HomeRow(listOf(one.box), whole = wideNow(one, sight) || alone(one)))
                        i++
                    }
                }
            }
        }
    }
}

/** The room the boxes have, and how high each of them wants to be. */
class Room(val width: Float, val gap: Float, val height: (HomeBox) -> Float) {
    private fun column(count: Int) = (width - gap * (count - 1)) / count

    private fun width(row: HomeRow, count: Int) = column(count).let { if (row.whole) it else (it - gap) / 2 }

    fun widthOf(columns: List<List<Placed>>, box: HomeBox, sight: Sight): Float {
        val layout = HomeLayout(columns)
        val row = layout.rows(layout.columnOf(box), sight).firstOrNull { box in it.boxes } ?: return 0f
        return width(row, columns.size)
    }

    fun places(layout: HomeLayout, sight: Sight): Map<HomeBox, Place> = buildMap {
        layout.columns.indices.forEach { c ->
            var y = 0f
            for (row in layout.rows(c, sight)) {
                val high = row.boxes.maxOf(height)
                val wide = width(row, layout.columns.size)
                row.boxes.forEachIndexed { i, box ->
                    put(box, Place(c * (column(layout.columns.size) + gap) + i * (wide + gap), y, wide, high))
                }
                y += high + gap
            }
        }
    }
}

/** Both arrangements of this phone or tablet: for a narrow page and for a wide one. */
data class HomeLayouts(val one: HomeLayout = HomeLayout.ONE, val two: HomeLayout = HomeLayout.TWO) {
    fun of(columns: Int): HomeLayout = if (columns == 2) two else one

    fun with(layout: HomeLayout): HomeLayouts = if (layout.columns.size == 2) copy(two = layout) else copy(one = layout)
}
