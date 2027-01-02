package app.tether.phone.widget

import app.tether.phone.R
import app.tether.phone.link.Command
import app.tether.phone.link.PcState
import app.tether.phone.ui.ThisDevice

/** Everything the widget can offer, in the order it shows them. */
enum class WidgetButton(private val said: String, val icon: Int) {
    Wake("Wake", R.drawable.ic_bolt),
    Sleep("Sleep", R.drawable.ic_sleep),
    Lock("Lock", R.drawable.ic_lock),
    Restart("Restart", R.drawable.ic_restart),
    ShutDown("Shut down", R.drawable.ic_power),
    Black("Black screens", R.drawable.ic_monitor_off),
    TvMode("TV mode", R.drawable.ic_tv),
    Lights("Lights", R.drawable.ic_bulb),
    Mute("Mute", R.drawable.ic_mute),
    PlayPause("Play/pause", R.drawable.ic_pause),
    PhoneSound("Pause %s sound", R.drawable.ic_phone);

    val label get() = said.format(ThisDevice.word)
}

object WidgetButtons {
    const val MAX = 5

    val DEFAULT = listOf(
        WidgetButton.Wake,
        WidgetButton.Sleep,
        WidgetButton.TvMode,
        WidgetButton.Lights,
        WidgetButton.Mute,
    )

    /** Keeps the fixed order, no doubles, at most [MAX]; nothing at all means the default. */
    fun clean(chosen: Collection<WidgetButton>): List<WidgetButton> =
        WidgetButton.entries.filter { it in chosen }.take(MAX).ifEmpty { DEFAULT }

    /** Tap in the chooser. A sixth button is refused, and so is removing the only one. */
    fun toggle(chosen: List<WidgetButton>, button: WidgetButton): List<WidgetButton> = when {
        button in chosen -> if (chosen.size == 1) chosen else chosen - button
        chosen.size >= MAX -> chosen
        else -> clean(chosen + button)
    }

    fun encode(buttons: List<WidgetButton>): String = buttons.joinToString(",") { it.name }

    /** The names in [text], as they are: nothing is added where there are none. */
    fun read(text: String?): List<WidgetButton> =
        text.orEmpty().split(",").mapNotNull { name -> WidgetButton.entries.firstOrNull { it.name == name } }

    fun decode(text: String?): List<WidgetButton> = clean(read(text))

    /** The command for a tap, from the PC's current state; `null` if the PC cannot do it. */
    fun command(button: WidgetButton, state: PcState): Command? = when (button) {
        WidgetButton.Wake -> null
        WidgetButton.Sleep -> Command.Sleep
        WidgetButton.Lock -> Command.Lock
        WidgetButton.Restart -> Command.Restart
        WidgetButton.ShutDown -> Command.ShutDown
        WidgetButton.Black -> state.black?.let { Command.SetBlack(!it) }
        WidgetButton.TvMode -> state.tvMode?.let { Command.SetTvMode(!it) }
        WidgetButton.Lights -> state.lights?.let { Command.SetLights(!it) }
        WidgetButton.Mute -> state.muted?.let { Command.SetMuted(!it) }
        WidgetButton.PlayPause -> Command.PlayPause
        WidgetButton.PhoneSound -> state.phoneAudioPaused?.let { Command.SetPhoneAudioPaused(!it) }
    }

    /** Restart and Shut down always ask first. */
    fun needsConfirm(button: WidgetButton): Boolean =
        button == WidgetButton.Restart || button == WidgetButton.ShutDown

    /** Drawn filled: a switch that was on when last seen. */
    fun isOn(button: WidgetButton, state: PcState?): Boolean = when (button) {
        WidgetButton.Black -> state?.black == true
        WidgetButton.TvMode -> state?.tvMode == true
        WidgetButton.Mute -> state?.muted == true
        WidgetButton.PhoneSound -> state?.phoneAudioPaused == true
        else -> false
    }

    fun icon(button: WidgetButton, state: PcState?): Int =
        if (button == WidgetButton.Black && isOn(button, state)) R.drawable.ic_monitor else button.icon

    fun label(button: WidgetButton, state: PcState?): String = when {
        // As on Home: what the next press does.
        button == WidgetButton.Black && isOn(button, state) -> "Show screens"
        button != WidgetButton.PhoneSound -> button.label
        state?.phoneAudioPaused == true -> "Audio paused"
        else -> "Pause audio"
    }
}
