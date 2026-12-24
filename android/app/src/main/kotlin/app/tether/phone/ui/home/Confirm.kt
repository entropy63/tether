package app.tether.phone.ui.home

import app.tether.phone.R
import app.tether.phone.link.Command

/** What to ask before doing something that loses work. */
data class Confirmation(val icon: Int, val question: String, val loss: String, val action: String)

/** Restart and Shut down always ask first; nothing else does. */
fun confirmationFor(command: Command, pcName: String): Confirmation? = when (command) {
    Command.ShutDown -> Confirmation(R.drawable.ic_power, "Shut down $pcName?", LOSS, "Shut down")
    Command.Restart -> Confirmation(R.drawable.ic_restart, "Restart $pcName?", LOSS, "Restart")
    else -> null
}

private const val LOSS = "Unsaved work on the PC will be lost."
