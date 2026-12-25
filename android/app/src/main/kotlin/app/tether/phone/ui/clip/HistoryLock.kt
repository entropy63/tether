package app.tether.phone.ui.clip

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** How a fingerprint or screen lock check ended. */
enum class CheckResult {
    Passed,
    /** The person closed it, or it gave up on them. */
    Cancelled,
    /** Android took it away, for example because the app left the screen. */
    Interrupted,
}

/**
 * Whether the history has been opened with the fingerprint since the app came to the
 * front. Kept by the app, so going to Home and back does not ask again.
 */
class HistoryLock {
    var unlocked by mutableStateOf(false)
        private set
    private var asking = false
    private var declined = false

    /**
     * Whether to put up the check now. [auto] is the lock screen asking by itself, which
     * it does once; after a "no" only the button asks.
     */
    fun startAsking(auto: Boolean): Boolean {
        if (unlocked || (auto && (asking || declined))) return false
        asking = true
        return true
    }

    fun answered(result: CheckResult) {
        asking = false
        when (result) {
            CheckResult.Passed -> {
                unlocked = true
                declined = false
            }
            CheckResult.Cancelled -> declined = true
            CheckResult.Interrupted -> {}
        }
    }

    /** The app left the screen. */
    fun leftForeground() {
        unlocked = false
        declined = false
    }

    /** The person went to another tab: coming back may ask by itself again. */
    fun leftTab() {
        declined = false
    }
}

enum class Gate {
    Open,
    /** The lock is wanted, but this phone has no screen lock to check against. */
    NoScreenLock,
    Locked,
}

fun gate(lockHistory: Boolean, hasScreenLock: Boolean, unlocked: Boolean): Gate = when {
    !lockHistory -> Gate.Open
    !hasScreenLock -> Gate.NoScreenLock
    unlocked -> Gate.Open
    else -> Gate.Locked
}
