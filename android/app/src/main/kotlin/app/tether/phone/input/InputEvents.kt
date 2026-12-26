package app.tether.phone.input

import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.addJsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.put
import kotlin.math.abs

/** The limits of one message, as `InputEvent::batch_is_valid` in tether-link has them. */
object Limits {
    const val EVENTS = 128
    /** Typed characters (code points) in one message. */
    const val TEXT = 512
    const val MOVE = 5_000
    const val SCROLL = 2_400
    /** Milliseconds one move may have taken. */
    const val OVER = 1_000
}

enum class MouseButton(val wire: String) { Left("left"), Right("right"), Middle("middle") }

enum class TouchPhase(val wire: String) { Down("down"), Move("move"), Up("up") }

/**
 * A key the PC presses as a key. Only the ones named here can be asked for, by the name
 * `Key` in tether-link gives them; the PC presses the key at that place whatever its
 * keyboard language, so a shortcut works in Arabic as it does in English.
 */
@JvmInline
value class PcKey private constructor(val wire: String) {
    companion object {
        val Escape = PcKey("escape")
        val Tab = PcKey("tab")
        val Enter = PcKey("enter")
        val Delete = PcKey("delete")
        val Backspace = PcKey("backspace")

        private val names = mapOf(
            ' ' to "space", '-' to "minus", '=' to "equals", '[' to "left_bracket", ']' to "right_bracket",
            '\\' to "backslash", ';' to "semicolon", '\'' to "quote", ',' to "comma", '.' to "period",
            '/' to "slash", '`' to "backtick",
        )

        /** What shares its key with another character on a US keyboard. */
        private val shifted = "_+{}|:\"<>?~!@#\$%^&*()".zip("-=[]\\;',./`1234567890").toMap()

        /** The letters of the Arabic (101) layout, by the key they are on. */
        private val arabic = "ضصثقفغعهخحجدشسيبلاتنمكطئءؤرىةوزظذأإآ".zip("qwertyuiop[]asdfghjkl;'zxcvnm,./`hyn").toMap()

        private fun name(c: Char): String? {
            val plain = when (c) {
                in 'a'..'z', in '0'..'9' -> return c.toString()
                in 'A'..'Z' -> return c.lowercaseChar().toString()
                // Arabic digits.
                in '\u0660'..'\u0669' -> return (c - '\u0660').toString()
                else -> shifted[c] ?: arabic[c] ?: c
            }
            return if (plain in 'a'..'z' || plain in '0'..'9') plain.toString() else names[plain]
        }

        /** The key for the one character [text], if there is one. */
        fun of(text: String): PcKey? = if (text.isEmpty()) null else at(text, 0).takeIf { it.second == text.length }?.first

        /** The key for what begins at [index] of [text], and how much of the text it is. */
        internal fun at(text: String, index: Int): Pair<PcKey?, Int> {
            val c = text[index]
            // Lam-alef is one key, typed as the two letters or as the one that joins them.
            if (c == 'ل' && text.getOrNull(index + 1) == 'ا') return PcKey("b") to 2
            if (c == '\uFEFB') return PcKey("b") to 1
            return name(c)?.let(::PcKey) to Character.charCount(text.codePointAt(index))
        }
    }
}

/** One thing the touchpad or keyboard did. */
sealed interface InputEvent {
    /** [over]: how many milliseconds the finger took. 0 says nothing of it. */
    data class Move(val dx: Int, val dy: Int, val over: Int = 0) : InputEvent
    /** 120 is one notch of the wheel; positive is away from the person (up). */
    data class Scroll(val dy: Int) : InputEvent
    data class Button(val button: MouseButton, val down: Boolean) : InputEvent
    data class Click(val button: MouseButton) : InputEvent

    /** Which key was pressed must never reach a log either. */
    data class Key(val key: PcKey) : InputEvent {
        override fun toString() = "Key"
    }

    /** Hold or let go of Ctrl, Win, Alt or Shift. */
    data class Hold(val modifier: PcModifier, val down: Boolean) : InputEvent

    /** One finger of the PC's touch screen; [x] and [y] are pixels of its desktop. */
    data class Touch(val id: Int, val phase: TouchPhase, val x: Int, val y: Int) : InputEvent

    /** What was typed. It must never reach a log, so it does not print itself. */
    class Text(val text: String) : InputEvent {
        override fun equals(other: Any?) = other is Text && other.text == text
        override fun hashCode() = text.hashCode()
        override fun toString() = "Text"
    }
}

private fun JsonObjectBuilder.event(event: InputEvent) {
    when (event) {
        is InputEvent.Move -> {
            put("do", "move")
            put("dx", event.dx)
            put("dy", event.dy)
            if (event.over > 0) put("over", event.over)
        }
        is InputEvent.Scroll -> {
            put("do", "scroll")
            put("dy", event.dy)
        }
        is InputEvent.Button -> {
            put("do", "button")
            put("button", event.button.wire)
            put("down", event.down)
        }
        is InputEvent.Click -> {
            put("do", "click")
            put("button", event.button.wire)
        }
        is InputEvent.Key -> {
            put("do", "key")
            put("key", event.key.wire)
        }
        is InputEvent.Hold -> {
            put("do", "hold")
            put("modifier", event.modifier.wire)
            put("down", event.down)
        }
        is InputEvent.Touch -> {
            put("do", "touch")
            put("id", event.id)
            put("phase", event.phase.wire)
            put("x", event.x)
            put("y", event.y)
        }
        is InputEvent.Text -> {
            put("do", "text")
            put("text", event.text)
        }
    }
}

fun List<InputEvent>.toJson(): String = buildJsonArray {
    forEach { addJsonObject { event(it) } }
}.toString()

/**
 * What waits to be sent. Moves and scrolls that pile up behind one another become one,
 * so that a slow link never builds a queue of them; the order of everything else stays.
 * Not thread safe.
 */
class InputQueue {
    private val events = ArrayDeque<InputEvent>()

    val isEmpty get() = events.isEmpty()

    fun clear() = events.clear()

    fun add(event: InputEvent) {
        val last = events.lastOrNull()
        when (event) {
            is InputEvent.Move -> {
                val dx = event.dx.coerceIn(-FAR, FAR)
                val dy = event.dy.coerceIn(-FAR, FAR)
                val over = event.over.coerceIn(0, Limits.OVER)
                if (last is InputEvent.Move && fits(last.dx + dx, Limits.MOVE) && fits(last.dy + dy, Limits.MOVE)) {
                    events.removeLast()
                    put(InputEvent.Move(last.dx + dx, last.dy + dy, (last.over + over).coerceAtMost(Limits.OVER)))
                } else {
                    // The PC spreads all it has not made yet over the time it heard last, so that is the
                    // time of what waits before this too. One flick can be more than a message lets one
                    // move be: each part of it says the same time.
                    val all = ((last as? InputEvent.Move)?.over ?: 0).plus(over).coerceAtMost(Limits.OVER)
                    val parts = (maxOf(abs(dx), abs(dy)) + Limits.MOVE - 1) / Limits.MOVE
                    for (i in 1..parts) {
                        fun part(of: Int) = of * i / parts - of * (i - 1) / parts
                        put(InputEvent.Move(part(dx), part(dy), all))
                    }
                }
            }
            is InputEvent.Scroll -> {
                val dy = event.dy.coerceIn(-Limits.SCROLL, Limits.SCROLL)
                if (last is InputEvent.Scroll && fits(last.dy + dy, Limits.SCROLL)) {
                    events.removeLast()
                    if (last.dy + dy != 0) events.addLast(InputEvent.Scroll(last.dy + dy))
                } else if (dy != 0) {
                    events.addLast(InputEvent.Scroll(dy))
                }
            }
            is InputEvent.Text -> if (event.text.isNotEmpty()) {
                if (last is InputEvent.Text) {
                    events.removeLast()
                    events.addLast(InputEvent.Text(last.text + event.text))
                } else {
                    events.addLast(event)
                }
            }
            is InputEvent.Touch -> {
                // Only where a finger is now matters: a waiting move of the same one is replaced.
                val at = if (event.phase == TouchPhase.Move) {
                    events.indexOfLast { it is InputEvent.Touch && it.id == event.id }
                } else {
                    -1
                }
                if (at >= 0 && (events[at] as InputEvent.Touch).phase == TouchPhase.Move) {
                    events[at] = event
                } else {
                    events.addLast(event)
                }
            }
            else -> events.addLast(event)
        }
    }

    private fun put(move: InputEvent.Move) {
        if (move.dx != 0 || move.dy != 0) events.addLast(move)
    }

    private fun fits(value: Int, most: Int) = abs(value) <= most

    private companion object {
        /** Farther than any finger goes at once; it keeps the parts of a move few. */
        const val FAR = 20 * Limits.MOVE
    }

    /** The next message: as much from the front as one may hold. Long texts are cut. */
    fun take(): List<InputEvent> {
        val batch = ArrayList<InputEvent>()
        var room = Limits.TEXT
        while (batch.size < Limits.EVENTS) {
            val next = events.firstOrNull() ?: break
            if (next !is InputEvent.Text) {
                batch.add(events.removeFirst())
                continue
            }
            val length = next.text.codePointCount(0, next.text.length)
            if (length <= room) {
                batch.add(events.removeFirst())
                room -= length
            } else {
                if (room > 0) {
                    // Between code points, never inside one.
                    val cut = next.text.offsetByCodePoints(0, room)
                    batch.add(InputEvent.Text(next.text.substring(0, cut)))
                    events[0] = InputEvent.Text(next.text.substring(cut))
                }
                break
            }
        }
        return batch
    }
}
