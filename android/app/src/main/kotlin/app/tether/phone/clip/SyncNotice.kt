package app.tether.phone.clip

import android.os.Handler
import android.os.Looper

/**
 * Which notice says that sync runs.
 *
 * Clear all takes the service's own notice away. An ordinary notice then takes its place,
 * which comes back when it is cleared. Hide takes either away until sync starts again. Android
 * may not let an app do that to the service's own: then the person swipes it away, which for a
 * minute means Hide as well. A locked phone lets nobody swipe it away, so there the minute
 * starts with the unlocking.
 */
class SyncNotice(private val notices: Notices) {
    private enum class State {
        Off,
        /** The service's own. */
        Normal,
        /** The service's own was taken away by Hide; whether it went is seen in a moment. */
        Looking,
        /** It did not go. It asks to be swiped away. */
        Asking,
        /** The ordinary one. */
        Returned,
        Hidden,
    }

    /** What there is to say. */
    private data class Said(
        val status: SyncStatus, val audioOn: Boolean?, val locked: Boolean,
        /** Whose sound the button is for. */
        val pc: String? = null,
    )

    private val main = Handler(Looper.getMainLooper())
    private var state = State.Off
    private var said = Said(SyncStatus.Off, null, false)
    /** What the notice that is there says. */
    private var posted: Pair<State, Said>? = null
    /** The minute for the swipe runs. */
    private var counting = false

    init {
        // One left by a process that Android ended stands for nothing.
        notices.cancelReturned()
    }

    /** The service runs and shows its own notice, with this. */
    @Synchronized
    fun started(status: SyncStatus, audioOn: Boolean?, locked: Boolean = false) {
        note(status, audioOn, locked)
        become(State.Normal)
        posted = state to said
        notices.cancelReturned()
    }

    /** The service's own notice goes with it. */
    @Synchronized
    fun stopped() {
        become(State.Off)
        notices.cancelReturned()
    }

    /** There may be something new to say. */
    @Synchronized
    fun show(status: SyncStatus, audioOn: Boolean?, locked: Boolean = false) {
        note(status, audioOn, locked)
        // Swiped away, and the news of it is still on its way: this must not bring it back.
        if (state == State.Asking && !notices.serviceShown()) become(State.Hidden)
        post()
        if (state == State.Asking) count()
    }

    /** By Clear all or by a swipe: Android does not say which. */
    @Synchronized
    fun cleared(status: SyncStatus, audioOn: Boolean?, locked: Boolean = false) {
        note(status, audioOn, locked)
        when (state) {
            State.Off, State.Hidden, State.Looking -> return
            // A change, or a new start, brought the service's own back before this was told.
            // One posted only just now may not be in Android's list yet: then two show until the
            // next clear or the end of sync. The other way round, none at all, would be worse.
            State.Normal -> if (notices.serviceShown()) return else become(State.Returned)
            State.Asking -> if (notices.serviceShown()) return else become(State.Hidden)
            State.Returned -> posted = null
        }
        post()
    }

    @Synchronized
    fun hide() {
        if (state == State.Off || state == State.Looking) return
        val own = state == State.Normal || state == State.Asking
        become(State.Hidden)
        notices.cancelReturned()
        // It can also be there beside the ordinary one, or after that was hidden: see [cleared].
        if (own || notices.serviceShown()) {
            become(State.Looking)
            notices.cancelService()
            main.postDelayed(::look, LOOK_MS)
        }
    }

    /** Android takes a notice away a moment after it was told to, if it does. */
    @Synchronized
    private fun look() {
        if (state != State.Looking) return
        if (!notices.serviceShown()) return become(State.Hidden)
        become(State.Asking)
        post()
        count()
    }

    /** A minute from here on, or from the unlocking on. A change in between does not start it anew. */
    private fun count() {
        if (counting == !said.locked) return
        counting = !said.locked
        if (counting) main.postDelayed(::giveUp, SWIPE_MS) else main.removeCallbacksAndMessages(null)
    }

    @Synchronized
    private fun giveUp() {
        if (state != State.Asking) return
        // Swiped away just now, the news of it is still on its way.
        become(if (notices.serviceShown()) State.Normal else State.Hidden)
        post()
    }

    private fun note(status: SyncStatus, audioOn: Boolean?, locked: Boolean) {
        // Without the PC there is no button for the sound.
        said = Said(status, audioOn.takeIf { Notices.connected(status) }, locked, notices.pc())
    }

    private fun become(next: State) {
        state = next
        posted = null
        counting = false
        main.removeCallbacksAndMessages(null)
    }

    /** Only what is new, or not there: without permission nothing was shown. */
    private fun post() {
        val own = state == State.Normal || state == State.Asking
        if (!own && state != State.Returned) return
        val now = state to said
        if (now == posted && if (own) notices.serviceShown() else notices.returnedShown()) return
        posted = now
        if (own) notices.update(said.status, said.audioOn, said.locked, swipe = state == State.Asking)
        else notices.returned(said.status, said.audioOn, said.locked)
    }

    private companion object {
        const val LOOK_MS = 400L
        const val SWIPE_MS = 60_000L
    }
}
