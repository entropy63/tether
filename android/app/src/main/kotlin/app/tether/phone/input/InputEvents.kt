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
}

enum class MouseButton(val wire: String) { Left("left"), Right("right") }

/** The keys that are not typed as text. */
enum class PcKey(val wire: String) {
    Escape("escape"),
    Tab("tab"),
    Enter("enter"),
    Delete("delete"),
    Backspace("backspace"),
}

/** One thing the touchpad or keyboard did. */
sealed interface InputEvent {
    data class Move(val dx: Int, val dy: Int) : InputEvent
    /** 120 is one notch of the wheel; positive is away from the person (up). */
    data class Scroll(val dy: Int) : InputEvent
    data class Button(val button: MouseButton, val down: Boolean) : InputEvent
    data class Click(val button: MouseButton) : InputEvent
    data class Key(val key: PcKey) : InputEvent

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
                val dx = event.dx.coerceIn(-Limits.MOVE, Limits.MOVE)
                val dy = event.dy.coerceIn(-Limits.MOVE, Limits.MOVE)
                if (last is InputEvent.Move && fits(last.dx + dx, Limits.MOVE) && fits(last.dy + dy, Limits.MOVE)) {
                    events.removeLast()
                    put(InputEvent.Move(last.dx + dx, last.dy + dy))
                } else {
                    put(InputEvent.Move(dx, dy))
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
            else -> events.addLast(event)
        }
    }

    private fun put(move: InputEvent.Move) {
        if (move.dx != 0 || move.dy != 0) events.addLast(move)
    }

    private fun fits(value: Int, most: Int) = abs(value) <= most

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
