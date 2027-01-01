package app.tether.phone.ui.stats

import app.tether.phone.link.GpuStats
import app.tether.phone.link.PcStats

/** What the graphs show. */
const val WINDOW_MS = 60_000L

/** Two readings further apart than this are not joined: nobody knows what was between them. */
const val JOINED_MS = 5_000L

/** Room for a minute of readings, however fast the PC answers: they are at least 600 ms apart. */
private const val ROOM = 128

/** How hot a part is. The words are always shown with the colour. */
enum class HeatLevel(val word: String) { Normal(""), Hot("Hot"), VeryHot("Very hot") }

/**
 * Whether a part is hot. It takes [ROW] readings in a row to say so, and [SLACK] degrees less to
 * take it back, so that a temperature around a limit does not flicker.
 */
class HeatWatch(private val hot: Int, private val veryHot: Int) {
    var level = HeatLevel.Normal
        private set
    private var hotFor = 0
    private var veryHotFor = 0
    private var missing = 0

    fun add(celsius: Int?) {
        if (celsius == null) {
            hotFor = 0
            veryHotFor = 0
            // One that is left out now and then does not make it cool.
            if (++missing >= ROW) level = HeatLevel.Normal
            return
        }
        missing = 0
        hotFor = if (celsius >= hot) hotFor + 1 else 0
        veryHotFor = if (celsius >= veryHot) veryHotFor + 1 else 0
        if (level == HeatLevel.VeryHot && celsius <= veryHot - SLACK) level = HeatLevel.Hot
        if (level == HeatLevel.Hot && celsius <= hot - SLACK) level = HeatLevel.Normal
        if (veryHotFor >= ROW) {
            level = HeatLevel.VeryHot
        } else if (hotFor >= ROW && level == HeatLevel.Normal) {
            level = HeatLevel.Hot
        }
    }

    fun reset() {
        level = HeatLevel.Normal
        hotFor = 0
        veryHotFor = 0
        missing = 0
    }

    companion object {
        const val ROW = 3
        const val SLACK = 3
        fun processor() = HeatWatch(85, 95)
        fun graphics() = HeatWatch(83, 92)
    }
}

/** One value over the last minute. NaN where the PC could not tell. */
class Line {
    internal val values = FloatArray(ROOM) { Float.NaN }

    /** The highest of the last minute, or `null` where there is none. */
    var most: Float? = null
        internal set
}

/** What is kept of one graphics card. */
class CardLines {
    val load = Line()
    val heat = Line()
    val watch = HeatWatch.graphics()
}

/**
 * The last minute of readings, by the time they came. In memory only and of a fixed size; it goes
 * with the visit to the tab. Used on one thread.
 */
class StatsHistory {
    private val times = LongArray(ROOM)

    /** Nothing is known of the time before this reading: the line starts anew. */
    private val anew = BooleanArray(ROOM)
    private var paused = false

    /** How many readings are kept. */
    var size = 0
        private set

    /** When the last one came: the right end of the graphs. */
    val end: Long get() = if (size == 0) 0 else times[size - 1]

    val processor = Line()
    val processorHeat = Line()
    val processorWatch = HeatWatch.processor()
    val memory = Line()
    val down = Line()
    val up = Line()

    private val byName = LinkedHashMap<String, CardLines>()

    /** Those of the last reading, in its order. */
    var cards: List<CardLines> = emptyList()
        private set

    /** Nobody looks for now, or the PC did not answer: what comes next is not joined to this. */
    fun pause() {
        paused = true
        processorWatch.reset()
        byName.values.forEach { it.watch.reset() }
    }

    fun add(now: Long, stats: PcStats) {
        makeRoom(now)
        times[size] = now
        anew[size] = paused || size == 0 || now - times[size - 1] > JOINED_MS
        paused = false

        val names = HashMap<String, Int>()
        val read = LinkedHashMap<String, GpuStats>()
        cardsOf(stats).forEach { card ->
            // Two of the same kind are told apart by their order.
            val number = names.merge(card.name, 1, Int::plus)
            read["${card.name}\n$number"] = card
        }
        cards = read.keys.map { byName.getOrPut(it, ::CardLines) }

        put(processor, stats.cpuPercent)
        put(processorHeat, stats.cpuCelsius)
        processorWatch.add(stats.cpuCelsius)
        put(memory, stats.memory?.takeIf { it.total > 0 }?.let { it.used * 100f / it.total })
        put(down, stats.netDown)
        put(up, stats.netUp)
        byName.forEach { (name, lines) ->
            val card = read[name]
            put(lines.load, card?.percent)
            put(lines.heat, card?.celsius)
            lines.watch.add(card?.celsius)
        }
        size++
        everyLine(::measure)
        // One that has been gone for a minute.
        byName.values.removeAll { it.load.most == null && it.heat.most == null && it !in cards }
    }

    private fun put(line: Line, value: Number?) {
        line.values[size] = value?.toFloat() ?: Float.NaN
    }

    private fun measure(line: Line) {
        var most = Float.NaN
        for (i in 0 until size) if (!(line.values[i] <= most) && !line.values[i].isNaN()) most = line.values[i]
        line.most = most.takeUnless { it.isNaN() }
    }

    private fun everyLine(use: (Line) -> Unit) {
        listOf(processor, processorHeat, memory, down, up).forEach(use)
        byName.values.forEach {
            use(it.load)
            use(it.heat)
        }
    }

    private fun makeRoom(now: Long) {
        // The newest of those that are too old stays: the line comes in from the left edge.
        var old = 0
        while (old + 1 < size && times[old + 1] <= now - WINDOW_MS) old++
        // Unless no line comes from it.
        if (old < size && times[old] < now - WINDOW_MS && (old + 1 == size || anew[old + 1])) old++
        if (size - old == ROOM) old++
        if (old == 0) return
        val left = size - old
        times.copyInto(times, 0, old, size)
        anew.copyInto(anew, 0, old, size)
        everyLine { line ->
            line.values.copyInto(line.values, 0, old, size)
            line.values.fill(Float.NaN, left, size)
        }
        size = left
    }

    /**
     * Along the line from old to new, one [start] for every piece of it. 0 is a minute before
     * [end], 1 is [end]. What the PC could not tell, and a pause, are between two pieces.
     */
    internal inline fun walk(line: Line, start: (Float, Float) -> Unit, next: (Float, Float) -> Unit) {
        val from = end - WINDOW_MS
        for (i in 0 until size) {
            val value = valueAt(line, i)
            if (value.isNaN()) continue
            val joined = i > 0 && !startsAnew(i) && !valueAt(line, i - 1).isNaN()
            val at = timeAt(i)
            if (at < from) continue
            val x = (at - from) / WINDOW_MS.toFloat()
            if (!joined) {
                start(x, value)
                continue
            }
            val before = timeAt(i - 1)
            if (before < from) {
                // Where the way from the one before crosses the edge.
                val part = (from - before).toFloat() / (at - before)
                start(0f, valueAt(line, i - 1) + (value - valueAt(line, i - 1)) * part)
            }
            next(x, value)
        }
    }

    internal fun valueAt(line: Line, i: Int) = line.values[i]
    internal fun timeAt(i: Int) = times[i]
    internal fun startsAnew(i: Int) = anew[i]
}

/** The graphics cards of a reading, also of an older PC, which tells of one only. */
fun cardsOf(stats: PcStats): List<GpuStats> = stats.gpus.ifEmpty {
    if (stats.gpuName == null && stats.gpuPercent == null && stats.gpuCelsius == null) {
        emptyList()
    } else {
        listOf(GpuStats(stats.gpuName.orEmpty(), stats.gpuPercent, stats.gpuCelsius))
    }
}

private const val MB = 1024f * 1024

/** The top of the network's graph: 1, 2, 5, 10... MB/s, so that a little noise stays little. */
fun networkTop(most: Float): Long {
    var step = 1L
    while (true) {
        for (times in intArrayOf(1, 2, 5)) if (most <= step * times * MB) return step * times * MB.toLong()
        step *= 10
    }
}
