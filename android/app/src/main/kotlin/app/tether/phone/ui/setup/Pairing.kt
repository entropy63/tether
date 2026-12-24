package app.tether.phone.ui.setup

import app.tether.phone.link.LinkCode

/** Every Tether pairing code starts with this (crates/tether-link/src/pairing.rs). */
const val PAIR_PREFIX = "tether1:"

sealed interface PairState {
    data object Scanning : PairState
    data object Working : PairState
    data class Failed(val message: String) : PairState
}

/** Whether a scanned code should be tried: ours, nothing running, and not the one that just failed. */
fun shouldPair(code: String, state: PairState, lastFailed: String?): Boolean =
    code.trim().startsWith(PAIR_PREFIX) && state != PairState.Working && code != lastFailed

fun pairError(code: LinkCode): String = when (code) {
    LinkCode.CodeExpired -> "That code has expired. Show a new one on the PC and scan it."
    LinkCode.BadCode -> "That code did not work. Show a new one on the PC and scan it."
    LinkCode.Unreachable ->
        "Cannot reach the PC. Are the phone and PC on the same Wi-Fi? Check that the firewall on the PC allows Tether."
    LinkCode.WrongPc -> "Another device answered, not the PC that showed this code. Check the Wi-Fi and try again."
    LinkCode.Protocol -> "Pairing failed. Update Tether on the PC and phone, then try again."
    else -> "Pairing failed. Show a new code on the PC and try again."
}
