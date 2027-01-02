package app.tether.phone.find

import android.os.SystemClock
import app.tether.phone.data.PcEntry
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** What ringing does to the phone, so that tests can stand in for it. */
interface RingDevice {
    fun volume(): Int
    fun maxVolume(): Int
    /** The alarm volume. Android may refuse without a word, so [volume] is asked after. */
    fun setVolume(level: Int)
    /** Sound and vibration until [stopSound]; nothing when they are going already. */
    fun startSound()
    fun stopSound()
    /** The full screen, and the notification that stands in for it. */
    fun announce()
    fun dismiss()
    /** Run something after a time; what it returns calls it off. */
    fun after(millis: Long, block: () -> Unit): () -> Unit
}

/** What has to survive the app being closed. */
interface RingMemory {
    /** The number of the last call the phone rang for. Each PC counts by its own clock. [pc]: see [PcEntry.suffix]. */
    fun seen(pc: String): Long

    /** 0: none, as for a PC that is new. */
    fun setSeen(pc: String, number: Long)
    /** The alarm volume from before ringing, while it has not been put back. */
    var previousVolume: Int?
}

/** "Find my phone": rings once for each call, for a minute at most. */
class Ringer(
    private val device: RingDevice,
    private val memory: RingMemory,
    private val clock: () -> Long = SystemClock::elapsedRealtime,
) {
    private val _ringing = MutableStateFlow(false)
    val ringing: StateFlow<Boolean> = _ringing.asStateFlow()
    private var timeout: (() -> Unit)? = null
    /** Calls that arrive just after the person pressed Stop are not rung. */
    private var quiet = false
    /** When it started ringing lately, so no PC can keep it going. */
    private val recent = ArrayDeque<Long>()

    /** The PC that called last, `null` for the first one. */
    @get:Synchronized
    var caller: PcEntry? = null
        private set

    @Synchronized
    fun seen(pc: PcEntry? = null): Long = memory.seen(pc?.suffix.orEmpty())

    /** `false` when the phone has rung for this call of [pc] already. */
    @Synchronized
    fun ring(number: Long, pc: PcEntry? = null): Boolean {
        if (number == seen(pc)) return false
        memory.setSeen(pc?.suffix.orEmpty(), number)
        // By a clock that runs on while the phone sleeps.
        while (recent.isNotEmpty() && clock() - recent.first() >= RINGS_FORGOTTEN_MS) recent.removeFirst()
        if (quiet || (!_ringing.value && recent.size >= MOST_RINGS)) return false
        caller = pc
        // A new call while ringing only starts the minute again.
        timeout?.invoke()
        timeout = device.after(RING_FOR_MS, ::stop)
        if (!_ringing.value) {
            if (memory.previousVolume == null) memory.previousVolume = device.volume()
            _ringing.value = true
            recent.addLast(clock())
            device.setVolume(device.maxVolume())
            device.startSound()
            device.announce()
        }
        return true
    }

    /** The person pressed Stop: the phone is in their hand. */
    @Synchronized
    fun stopByPerson() {
        if (_ringing.value) {
            quiet = true
            device.after(QUIET_MS, ::endQuiet)
        }
        stop()
        // The notification can outlive the app that was ringing.
        device.dismiss()
    }

    @Synchronized
    private fun endQuiet() {
        quiet = false
    }

    @Synchronized
    fun stop() {
        timeout?.invoke()
        timeout = null
        if (!_ringing.value) return restore()
        _ringing.value = false
        device.stopSound()
        device.dismiss()
        val before = memory.previousVolume ?: return
        device.setVolume(before)
        if (device.volume() == before) memory.previousVolume = null
    }

    /** The ringing screen is in front, where Android always allows sound and volume. */
    @Synchronized
    fun shown() {
        if (!_ringing.value) return
        device.setVolume(device.maxVolume())
        device.startSound()
    }

    /**
     * Put the volume back if that did not happen: Android refused it from the background,
     * or the app was killed while ringing. A volume the person has changed since stays.
     */
    @Synchronized
    fun restore() {
        if (_ringing.value) return
        val before = memory.previousVolume ?: return
        val max = device.maxVolume()
        if (device.volume() == max) device.setVolume(before)
        if (device.volume() != max || before == max) memory.previousVolume = null
    }

    /** Another PC in its place, or none: its numbers have nothing to do with the old ones. */
    @Synchronized
    fun forget(pc: PcEntry? = null) {
        stop()
        memory.setSeen(pc?.suffix.orEmpty(), 0)
    }

    companion object {
        const val RING_FOR_MS = 60_000L
        const val QUIET_MS = 10_000L
        /** Most ringings within [RINGS_FORGOTTEN_MS]. */
        const val MOST_RINGS = 6
        const val RINGS_FORGOTTEN_MS = 10 * 60_000L
    }
}
