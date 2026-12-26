package app.tether.phone.clip

/**
 * Which notice says that sync runs.
 *
 * Clear all takes the service's own notice away, and an app may not take that one away
 * itself. So once it was cleared an ordinary notice takes its place, which comes back when
 * it is cleared and goes for good, until sync starts again, with its button Hide.
 */
class SyncNotice(private val notices: Notices) {
    private enum class State { Off, Normal, Returned, Hidden }

    private var state = State.Off

    init {
        // One left by a process that Android ended stands for nothing.
        notices.cancelReturned()
    }

    /** The service runs and shows its own notice. */
    @Synchronized
    fun started() {
        state = State.Normal
        notices.cancelReturned()
    }

    /** The service's own notice goes with it. */
    @Synchronized
    fun stopped() {
        state = State.Off
        notices.cancelReturned()
    }

    /** There is something new to say. */
    @Synchronized
    fun show(status: SyncStatus, audioOn: Boolean?) = when (state) {
        State.Normal -> notices.update(status, audioOn)
        State.Returned -> notices.returned(status, audioOn)
        // The other one would bring back what was hidden.
        State.Off, State.Hidden -> Unit
    }

    /** By Clear all or by a swipe: Android does not say which. */
    @Synchronized
    fun cleared(status: SyncStatus, audioOn: Boolean?) {
        if (state == State.Off || state == State.Hidden) return
        // A change, or a new start, brought the service's own back before this was told.
        // One posted only just now may not be in Android's list yet: then two show until the
        // next clear or the end of sync. The other way round, none at all, would be worse.
        if (state == State.Normal && notices.serviceShown()) return
        state = State.Returned
        notices.returned(status, audioOn)
    }

    @Synchronized
    fun hide() {
        if (state != State.Returned) return
        state = State.Hidden
        notices.cancelReturned()
    }
}
