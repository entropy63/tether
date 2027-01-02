package app.tether.phone.quick

import app.tether.phone.link.Command
import app.tether.phone.link.OnceResult
import app.tether.phone.link.PcState

/** The phone's sound on the PC (the PC makes that Bluetooth connection), as the PC says it. */
enum class Audio {
    On,
    /** Paused on the PC, where it stays until someone switches it on again. */
    Off,
    /** The PC has no phone chosen for its sound. */
    NotSetUp,
    /** The PC cannot be asked just now. */
    Away,
}

/** The two switches that are also in Quick Settings and on the notification. */
class QuickSwitches(
    val syncOn: () -> Boolean,
    val setSync: (Boolean) -> Unit,
    /** One short connection to the PC of this id, as for the widget; `null` is the one in use. */
    private val once: suspend (pc: String?, (PcState) -> Command?) -> OnceResult,
) {
    /**
     * Ask the PC, and with [turn] also switch. [turn] says what it should become, never
     * "the other way", so that a button that is out of date cannot do the opposite.
     */
    suspend fun audio(turn: Boolean? = null, pc: String? = null): Audio {
        var asked = false
        var paused: Boolean? = null
        val result = once(pc) { state ->
            asked = true
            paused = state.phoneAudioPaused
            if (turn == null || paused == null) null else Command.SetPhoneAudioPaused(!turn)
        }
        val before = paused
        return when {
            !asked -> Audio.Away
            before == null -> Audio.NotSetUp
            turn != null && result == OnceResult.Done -> if (turn) Audio.On else Audio.Off
            // Only looked, or the PC would not: it is as it was.
            result == OnceResult.CannotDo -> if (before) Audio.Off else Audio.On
            else -> Audio.Away
        }
    }
}
