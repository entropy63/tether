package app.tether.phone.input.pad

/**
 * What is said to the PC, and when. Only the newest state waits. A game looks 60 times a second,
 * so whatever goes down or is let go is told for [HOLDS] at least, each button for itself: a tap
 * is made longer for the PC, and never later. One tap or one short letting go can wait for its
 * turn, no more, so a finger that taps fast leaves no queue. Times are nanoseconds.
 * Not for several threads, and nothing is made anew for a message.
 */
class PadOutbox {
    /** The newest state, and what of it is down: the buttons and the two triggers, a bit each. */
    private var keys = 0
    private var sticks = 0L
    private var down = 0
    /** When the fingers last pressed or let go of each. */
    private val changedAt = LongArray(PARTS)
    /** How far each trigger went the last time it was pressed. */
    private var ltMost = 0
    private var rtMost = 0

    /** What the PC was told last, and since when it knows each of them as down or as let go. */
    private var toldKeys = 0
    private var toldSticks = 0L
    private var toldDown = 0
    private var toldAt = 0L
    private val since = LongArray(PARTS)

    /** Those that are as the PC was told, but were not in between. */
    private var blinked = 0

    /** The message [take] made, and what was known before it. */
    var outKeys = 0
        private set
    var outSticks = 0L
        private set
    private var beforeKeys = 0
    private var beforeSticks = 0L
    private var beforeDown = 0
    private var letGo = false

    fun set(keys: Int, sticks: Long, now: Long) {
        this.sticks = sticks
        val new = withoutOpposites(keys ushr 16) shl 16 or (keys and 0xFFFF)
        if (new == this.keys) return
        val lt = new shr 8 and 0xFF
        val rt = new and 0xFF
        val down = (new ushr 16) or (if (lt > 0) LT else 0) or (if (rt > 0) RT else 0)
        if (lt > 0) ltMost = if (this.down and LT == 0) lt else maxOf(ltMost, lt)
        if (rt > 0) rtMost = if (this.down and RT == 0) rt else maxOf(rtMost, rt)
        // Back to what the PC believes, it has something to learn all the same; and away from it, just that.
        val changed = down xor this.down
        each(changed) { changedAt[it] = now }
        blinked = (blinked or changed) and (down xor toldDown).inv()
        this.keys = new
        this.down = down
    }

    /** Everything is let go, with the next message and without a wait for what was only just pressed. */
    fun letGo() {
        keys = 0
        sticks = 0
        down = 0
        blinked = 0
        letGo = true
        each(toldDown) { since[it] = toldAt - HOLDS }
    }

    /** A new connection: the PC knows nothing yet, and what was tapped meanwhile is over. */
    fun begin(now: Long) {
        toldKeys = 0
        toldSticks = 0
        toldDown = 0
        toldAt = now - EVERY
        since.fill(now - HOLDS)
        blinked = 0
    }

    /** How long until something is to be said: 0 or less for now. */
    fun wait(now: Long): Long {
        val soonest = toldAt + SOONEST - now
        // How far a trigger is pressed waits for nothing.
        if (sticks != toldSticks || trigger(8, LT, toldDown, ltMost) != toldKeys shr 8 and 0xFF ||
            trigger(0, RT, toldDown, rtMost) != toldKeys and 0xFF
        ) return soonest
        var left = toldAt + EVERY - now
        each((down xor toldDown) or blinked) { left = minOf(left, maxOf(soonest, since[it] + HOLDS - now)) }
        return left
    }

    /** The next message, in [outKeys] and [outSticks]. [notSent] takes it back. */
    fun take(now: Long) {
        // Held up for long, a tap would surprise more than its loss does.
        each(blinked) { if (now - changedAt[it] > TAP_KEEPS) blinked = blinked and (1 shl it).inv() }
        var next = toldDown
        each((down xor toldDown) or blinked) { if (now - since[it] >= HOLDS) next = next xor (1 shl it) }
        next = oneWay(oneWay(next, SIDEWAYS), UPRIGHT)
        val turned = next xor toldDown
        each(turned) { since[it] = now }
        blinked = blinked and turned.inv()
        letGo = false

        beforeKeys = toldKeys
        beforeSticks = toldSticks
        beforeDown = toldDown
        outKeys = padKeys(next and BUTTONS, trigger(8, LT, next, ltMost), trigger(0, RT, next, rtMost))
        outSticks = sticks
        toldKeys = outKeys
        toldSticks = outSticks
        toldDown = next
        toldAt = now
    }

    /** The message of [take] has not left. Only the newest state waits on, and a tap for a moment. */
    fun notSent() {
        val turned = toldDown xor beforeDown
        toldKeys = beforeKeys
        toldSticks = beforeSticks
        toldDown = beforeDown
        // It was its turn, and still is.
        each(turned) { since[it] = toldAt - HOLDS }
        blinked = if (letGo) 0 else (blinked and turned.inv()) or (turned and (down xor toldDown).inv())
    }

    /** What to say of a trigger, when [next] is what the PC is to know as down. */
    private fun trigger(shift: Int, which: Int, next: Int, most: Int): Int {
        val now = keys shr shift and 0xFF
        val told = toldKeys shr shift and 0xFF
        return when {
            next and which == 0 -> 0
            now > 0 -> now
            told > 0 -> told
            else -> most
        }
    }

    /**
     * No D-pad goes both ways at once: the new side takes over, however short the other one was.
     * Both new, the one that is over already goes first, and its next message brings the other.
     */
    private fun oneWay(next: Int, pair: Int): Int {
        if (next and pair != pair) return next
        val new = pair and toldDown.inv()
        val over = pair and down.inv()
        val stays = if (new != pair) new else (if (over == 0) pair else over).takeLowestOneBit()
        return next and pair.inv() or stays
    }

    private inline fun each(which: Int, does: (Int) -> Unit) {
        var left = which
        while (left != 0) {
            does(left.countTrailingZeroBits())
            left = left and left - 1
        }
    }

    companion object {
        private const val MILLIS = 1_000_000L
        /** Between two messages at least: 125 a second at most. */
        const val SOONEST = 8 * MILLIS
        /** Without a change. */
        const val EVERY = 50 * MILLIS
        /** A press, and a letting go before the next press: a little longer than one picture of a game. */
        const val HOLDS = 20 * MILLIS
        /** For how long a tap waits for a link that takes nothing. */
        const val TAP_KEEPS = 250 * MILLIS

        private const val BUTTONS = 0xFFFF
        private const val LT = 0x10000
        private const val RT = 0x20000
        private const val PARTS = 18
    }
}
