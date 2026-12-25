package app.tether.phone.input

/**
 * The phone's keyboard edits a hidden field, and keyboards rewrite what they have
 * written (composing, autocorrect). So the PC is told the difference: one Backspace for
 * every code point that went, then what is new.
 */
object Typing {
    fun events(before: String, after: String): List<InputEvent> {
        val old = normalize(before)
        val new = normalize(after)
        var same = 0
        while (same < old.length && same < new.length) {
            val point = old.codePointAt(same)
            if (point != new.codePointAt(same)) break
            same += Character.charCount(point)
        }
        val events = ArrayList<InputEvent>()
        repeat(old.codePointCount(same, old.length)) { events.add(InputEvent.Key(PcKey.Backspace)) }
        var from = same
        fun text(to: Int) {
            if (to > from) events.add(InputEvent.Text(new.substring(from, to)))
        }
        for (i in same until new.length) {
            val key = when (new[i]) {
                '\n' -> PcKey.Enter
                '\t' -> PcKey.Tab
                else -> continue
            }
            text(i)
            events.add(InputEvent.Key(key))
            from = i + 1
        }
        text(new.length)
        return events
    }

    /**
     * Only what can be typed: new lines as `\n`, tabs, and no other control characters
     * or halves of a character. The PC refuses a message with anything else in it.
     */
    private fun normalize(text: String): String {
        val out = StringBuilder(text.length)
        var i = 0
        while (i < text.length) {
            val c = text[i]
            when {
                c == '\r' -> {
                    out.append('\n')
                    if (text.getOrNull(i + 1) == '\n') i++
                }
                c == '\u2028' || c == '\u2029' -> out.append('\n')
                c == '\n' || c == '\t' -> out.append(c)
                c.isISOControl() -> Unit
                c.isHighSurrogate() -> if (text.getOrNull(i + 1)?.isLowSurrogate() == true) {
                    out.append(c).append(text[i + 1])
                    i++
                }
                c.isLowSurrogate() -> Unit
                else -> out.append(c)
            }
            i++
        }
        return out.toString()
    }
}
