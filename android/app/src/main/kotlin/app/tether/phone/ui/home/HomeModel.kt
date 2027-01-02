package app.tether.phone.ui.home

import app.tether.phone.link.AudioOutput
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Mic
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.link.Projection
import app.tether.phone.link.TimerState
import app.tether.phone.ui.ThisDevice

enum class StatusDot { Ok, Off, Warn }

enum class WakeStyle {
    /** Not known yet: dashed outline. */
    Quiet,
    /** PC not reachable: the one solid accent button. */
    Solid,
    /** No use pressing it: faded. */
    Disabled,
}

/** A switch the PC has. `on == null`: not known, shown as a dash. */
data class Switch(val on: Boolean?)

/** The PC's microphone as it was last told of. */
data class MicUi(
    val mic: Mic,
    /** The PC is there, so this is how it is now and it can be changed. */
    val live: Boolean,
    /** When the PC said so. */
    val heard: Long,
)

/** `null` for a PC that tells of no microphone: then nothing about one is shown or sent. */
fun micUi(link: LinkUi): MicUi? {
    val live = link.state.takeIf { link.phase == Phase.Online }
    return (live ?: link.lastState)?.mic?.let { MicUi(it, live != null, link.stateAt) }
}

/** Everything the home screen shows. A `null` control is not shown at all. */
data class HomeUi(
    val pcName: String,
    val status: String,
    /** The status for the small header once the page is scrolled. */
    val shortStatus: String,
    val dot: StatusDot,
    /** Controls are live; otherwise they are faded and do nothing. */
    val enabled: Boolean,
    /** `null` while the PC is on: Shut down is in its place. */
    val wake: WakeStyle?,
    val volumeShown: Boolean,
    val volume: Int?,
    val muteShown: Boolean,
    val muted: Boolean?,
    /** All of them. */
    val outputs: List<AudioOutput>,
    /** Those in the tile, see [outputRows]. */
    val outputRows: List<AudioOutput>,
    val projectionShown: Boolean,
    val projection: Projection?,
    val lights: Switch?,
    val tvMode: Switch?,
    val phoneSound: Switch?,
    val timer: TimerState?,
    /** When all of this was read from the PC. */
    val stateAt: Long,
    val offerPairAgain: Boolean,
    val offerLocalNetwork: Boolean,
    /** The PC lists each app's volume, and can be asked now. */
    val mixerShown: Boolean = false,
    /** What TV mode does, if this PC can be told and can be asked now. */
    val tvOptions: TvOptions? = null,
    /** Not at home, with no away address to try. */
    val offerAway: Boolean = false,
    val mic: MicUi? = null,
    /** The PC's apps can be opened from here. */
    val appsShown: Boolean = false,
    /** The phone can be a controller for its games. */
    val gamepadShown: Boolean = false,
    /** The PC shows its downloads: a switch there. */
    val downloadsShown: Boolean = false,
    /** Whether the PC's monitors are black now. `null`: it cannot be changed, as from an older PC. */
    val black: Boolean? = null,
) {
    /** The boxes there is something to show in. */
    val boxes: Set<HomeBox>
        get() = HomeBox.entries.filterTo(mutableSetOf()) {
            when (it) {
                HomeBox.Power, HomeBox.Sound, HomeBox.Timer -> true
                HomeBox.Output -> outputs.isNotEmpty()
                HomeBox.Projection -> projectionShown
                HomeBox.Lights -> lights != null
                HomeBox.TvMode -> tvMode != null
                HomeBox.PhoneSound -> phoneSound != null
                HomeBox.Apps -> appsShown
                HomeBox.Gamepad -> gamepadShown
                HomeBox.Downloads -> downloadsShown
            }
        }
}

/** Shown before the PC has ever answered: assume it can do everything. */
private val Everything = PcState(
    volume = 0,
    muted = false,
    outputs = emptyList(),
    projection = Projection.Extend,
    lights = false,
    tvMode = false,
    phoneAudioPaused = false,
)

fun statusText(phase: Phase): String = when (phase) {
    Phase.NotPaired -> "Not paired"
    Phase.Connecting -> "Connecting…"
    Phase.Online -> "On"
    Phase.Off -> "Can't reach PC"
    Phase.NoNetwork -> "No network"
    Phase.NoAway -> "Not on your home Wi-Fi"
    Phase.NoPermission -> "Local network not allowed"
    Phase.Waking -> "Waking…"
    Phase.Forgotten -> "This PC no longer knows this ${ThisDevice.word}"
    Phase.WrongPc -> "Another device answered, not your PC"
    Phase.Mismatch -> "Update Tether on the PC and ${ThisDevice.word}"
}

/** Another computer is asked to wake the PC, and that only where Wake would do something. */
private val LinkUi.asking
    get() = askingHelper && phase in setOf(Phase.Off, Phase.NoAway, Phase.WrongPc, Phase.Connecting, Phase.Waking)

/** How it goes with the PC, where there is little room. */
fun shortStatus(link: LinkUi): String = if (link.asking) "Waking…" else when (link.phase) {
    Phase.Online -> "On"
    Phase.Off -> "Can't reach PC"
    Phase.NoNetwork -> "No network"
    Phase.NoAway -> "Not at home"
    Phase.Waking -> "Waking…"
    Phase.Connecting -> "Connecting…"
    else -> "Not connected"
}

fun statusDot(link: LinkUi): StatusDot = when (link.phase) {
    Phase.Online -> StatusDot.Ok
    Phase.WrongPc -> if (link.asking) StatusDot.Off else StatusDot.Warn
    Phase.Forgotten, Phase.Mismatch, Phase.NoPermission -> StatusDot.Warn
    else -> StatusDot.Off
}

fun homeUi(link: LinkUi): HomeUi {
    val live = link.state.takeIf { link.phase == Phase.Online }
    // What the PC can do: from the live state, else from the last one seen.
    val shape = live ?: link.lastState ?: Everything
    val asking = link.asking
    // Which one is in use is only known now.
    fun known(outputs: List<AudioOutput>) = if (live != null) outputs else outputs.map { it.copy(current = false) }
    return HomeUi(
        pcName = link.pcName.ifBlank { "Your PC" },
        status = if (asking) "Asking your other computer…" else statusText(link.phase),
        shortStatus = shortStatus(link),
        dot = statusDot(link),
        enabled = live != null,
        wake = when (link.phase) {
            Phase.Online -> null
            Phase.Connecting -> WakeStyle.Quiet
            // No packet can be sent from here.
            // Nor would it help a PC that answers but will not talk to this phone.
            Phase.NoNetwork, Phase.NoPermission, Phase.NotPaired, Phase.Forgotten, Phase.Mismatch -> WakeStyle.Disabled
            else -> if (asking) WakeStyle.Quiet else WakeStyle.Solid
        },
        volumeShown = shape.volume != null,
        volume = live?.volume,
        muteShown = shape.muted != null,
        muted = live?.muted,
        mixerShown = live?.mixer == true,
        tvOptions = live?.takeIf { it.tvMode != null }?.let { pc ->
            pc.tvSettings?.let { TvOptions(it, pc.outputs, pc.lights != null, pc.tvSoundMissing) }
        },
        outputs = known(shape.outputs),
        outputRows = known(outputRows(shape.outputs, link.outputBefore)),
        projectionShown = shape.projection != null,
        projection = live?.projection,
        lights = shape.lights?.let { Switch(live?.lights) },
        tvMode = shape.tvMode?.let { Switch(live?.tvMode) },
        phoneSound = shape.phoneAudioPaused?.let { Switch(live?.phoneAudioPaused) },
        timer = live?.timer,
        stateAt = link.stateAt,
        offerPairAgain = link.phase == Phase.Forgotten,
        offerLocalNetwork = link.phase == Phase.NoPermission,
        offerAway = link.phase == Phase.NoAway,
        mic = micUi(link),
        appsShown = shape.apps,
        gamepadShown = shape.gamepad,
        downloadsShown = shape.downloads == true,
        black = live?.black,
    )
}

/**
 * The two outputs in the tile: the one in use, and the one used [before] it or else the first
 * other. In the order of [outputs], so that a tapped row stays where it is.
 */
fun outputRows(outputs: List<AudioOutput>, before: String?): List<AudioOutput> {
    if (outputs.size <= 2) return outputs
    val earlier = outputs.firstOrNull { it.id == before }
    val first = outputs.firstOrNull { it.current } ?: earlier ?: outputs.first()
    val second = earlier?.takeIf { it != first } ?: outputs.firstOrNull { it != first }
    return outputs.filter { it == first || it == second }.take(2)
}

/** Seconds still to go, counted down on the phone between two reads. */
fun remainingSeconds(timer: TimerState, readAt: Long, now: Long): Long =
    (timer.remainingSecs - (now - readAt).coerceAtLeast(0) / 1000).coerceIn(0, timer.totalSecs)

fun countdownText(seconds: Long): String =
    "%d:%02d:%02d".format(java.util.Locale.ROOT, seconds / 3600, seconds / 60 % 60, seconds % 60)

fun durationText(totalSeconds: Long): String {
    val minutes = totalSeconds / 60
    val hours = minutes / 60
    val rest = minutes % 60
    return when {
        hours == 0L -> "$rest min"
        rest == 0L -> if (hours == 1L) "1 hour" else "$hours hours"
        else -> "$hours h $rest min"
    }
}
