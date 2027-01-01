package app.tether.phone.input.pad

/** What time it is. A plain `() -> Long` would make an object of each answer. */
fun interface Clock {
    fun now(): Long
}
