package app.tether.copyprobe

/** What in an event of the system interface may mean that something was copied. */
enum class Signal { Toast, Window }

fun signalOf(isToast: Boolean, isWindow: Boolean, className: CharSequence?): Signal? = when {
    isToast && className?.contains("Toast") == true -> Signal.Toast
    isWindow -> Signal.Window
    else -> null
}

/**
 * Which copies have been seen, by the time Android stamps on each: a signal that brings
 * no new one is nothing, so a false alarm can never pass for a copy.
 */
class Copies(private var last: Long = 0) {
    fun isNew(stamp: Long, now: Long): Boolean {
        if (stamp == last || now - stamp > FRESH_MS) return false
        last = stamp
        return true
    }

    companion object {
        /** An older clip was not copied just now. */
        const val FRESH_MS = 5_000L
    }
}
