package app.tether.phone.input

/** The keys a person holds while pressing another, in the order they are shown and pressed. */
enum class PcModifier(val wire: String, val label: String) {
    Ctrl("ctrl", "Ctrl"),
    Win("win", "Win"),
    Alt("alt", "Alt"),
    Shift("shift", "Shift"),
}

/** How a toggle stands: off, on for the next key or click, or on until tapped again. */
enum class Latch { Off, Once, Locked }

/**
 * The four toggles. A key is pressed on the PC only when there is something to hold it
 * for, so that a tap on a toggle by itself does nothing there.
 *
 * Each call gives back what to send, in order. Not thread safe.
 */
class Modifiers(private val clock: () -> Long) {
    private val latch = PcModifier.entries.associateWith { Latch.Off }.toMutableMap()
    /** Pressed on the PC, as far as what was queued says. */
    private val down = LinkedHashSet<PcModifier>()
    /** Every one pressed since the last release: a queued release may have been dropped. */
    private val pressed = LinkedHashSet<PcModifier>()
    private val tappedAt = mutableMapOf<PcModifier, Long>()
    /** Ctrl is down for a pinch, not for a toggle. */
    private var pinching = false

    val holding get() = down.isNotEmpty()
    private val active get() = latch.values.any { it != Latch.Off }

    /** The toggles that are on. */
    fun shown(): Map<PcModifier, Latch> = latch.filterValues { it != Latch.Off }

    fun tap(modifier: PcModifier): List<InputEvent> {
        val now = clock()
        val next = when (latch.getValue(modifier)) {
            Latch.Off -> Latch.Once
            Latch.Once -> if (now - tappedAt.getValue(modifier) <= DOUBLE_TAP_MS) Latch.Locked else Latch.Off
            Latch.Locked -> Latch.Off
        }
        tappedAt[modifier] = now
        latch[modifier] = next
        return if (next == Latch.Off) up(modifier) else emptyList()
    }

    /** What [event] becomes with the toggles as they stand. [dragging]: a mouse button is held. */
    fun apply(event: InputEvent, dragging: Boolean): List<InputEvent> = when (event) {
        is InputEvent.Text -> if (active) typed(event.text, dragging) else listOf(event)
        is InputEvent.Key, is InputEvent.Click -> press(again = true) + event + spend(dragging)
        is InputEvent.Button -> if (event.down) press(again = true) + event else listOf(event) + spend(dragging)
        is InputEvent.Scroll -> press(again = false) + event
        else -> listOf(event)
    }

    /** The fingers are off the pad: a scroll is over. */
    fun lifted(dragging: Boolean): List<InputEvent> = spend(dragging)

    /** With another toggle on, Ctrl and the wheel would be some other shortcut. */
    val canZoom get() = latch.none { (key, state) -> key != PcModifier.Ctrl && state != Latch.Off }

    /** Turn the wheel by [notches] with Ctrl held, which stays down until [zoomDone]. */
    fun zoom(notches: Int): List<InputEvent> {
        val turn = InputEvent.Scroll(notches * Wheel.NOTCH)
        // A Ctrl that is on does it by itself.
        if (latch.getValue(PcModifier.Ctrl) != Latch.Off) return press(again = false) + turn
        pinching = true
        if (!down.add(PcModifier.Ctrl)) return listOf(turn)
        pressed.add(PcModifier.Ctrl)
        return listOf(InputEvent.Hold(PcModifier.Ctrl, true), turn)
    }

    fun zoomDone(): List<InputEvent> {
        if (!pinching) return emptyList()
        pinching = false
        return if (latch.getValue(PcModifier.Ctrl) == Latch.Off) up(PcModifier.Ctrl) else emptyList()
    }

    /** The Windows key by itself, which opens the Start menu. */
    fun start(): List<InputEvent> {
        val before = down.toList().asReversed().flatMap(::up)
        PcModifier.entries.filter { latch[it] == Latch.Once || it == PcModifier.Win }.forEach { latch[it] = Latch.Off }
        return before + InputEvent.Hold(PcModifier.Win, true) + InputEvent.Hold(PcModifier.Win, false)
    }

    /** Turn every toggle off. A pinch keeps the Ctrl it holds. */
    fun off(): List<InputEvent> {
        val on = shown().keys
        on.forEach { latch[it] = Latch.Off }
        return down.filter { it in on && !(pinching && it == PcModifier.Ctrl) }.asReversed().flatMap(::up)
    }

    /** Let go of everything and turn every toggle off. */
    fun release(): List<InputEvent> {
        val events = pressed.toList().asReversed().map { InputEvent.Hold(it, false) }
        forget()
        return events
    }

    /** The PC has let go by itself. */
    fun forget() {
        down.clear()
        pressed.clear()
        pinching = false
        latch.keys.forEach { latch[it] = Latch.Off }
    }

    /**
     * With [again], also the ones already down: should the PC have let go of one after
     * a silence, this presses it anew, and otherwise it changes nothing.
     */
    private fun press(again: Boolean): List<InputEvent> =
        PcModifier.entries.filter { latch[it] != Latch.Off && (again || it !in down) }.map {
            down.add(it)
            pressed.add(it)
            InputEvent.Hold(it, true)
        }

    private fun up(modifier: PcModifier): List<InputEvent> =
        if (down.remove(modifier)) listOf(InputEvent.Hold(modifier, false)) else emptyList()

    /** What was on for one time only has had its time. */
    private fun spend(dragging: Boolean): List<InputEvent> {
        if (dragging) return emptyList()
        // Let go in the reverse of the order they went down, as fingers do.
        return down.filter { latch[it] == Latch.Once }.asReversed().flatMap {
            latch[it] = Latch.Off
            up(it)
        }
    }

    /** With a toggle on, letters are real key presses, or no shortcut would work. */
    private fun typed(text: String, dragging: Boolean): List<InputEvent> {
        val events = ArrayList<InputEvent>()
        var at = 0
        while (at < text.length && active) {
            val (key, length) = PcKey.at(text, at)
            if (key != null) events += press(again = true) + InputEvent.Key(key) + spend(dragging)
            at += length
        }
        if (at < text.length) events += InputEvent.Text(text.substring(at))
        return events
    }

    companion object {
        /** A second tap within this locks the toggle. */
        const val DOUBLE_TAP_MS = 400L
    }
}
