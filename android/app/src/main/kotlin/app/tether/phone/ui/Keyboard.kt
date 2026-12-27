package app.tether.phone.ui

import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imeAnimationSource
import androidx.compose.foundation.layout.imeAnimationTarget
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp

/** With less than this it is no keyboard to type on, but the thin strip that some show beside a real one. */
private val KEYBOARD = 100.dp

/** The phone's keyboard, as Android tells of it: its height [now], and those it slides [from] and [to]. */
internal class PhoneKeyboard(private val now: WindowInsets, private val from: WindowInsets, private val to: WindowInsets) {
    /** Its height in pixels; while it slides, from the first step to the last, that of all of it. */
    fun high(density: Density): Int {
        val high = now.getBottom(density)
        val end = to.getBottom(density)
        return if (high == 0 || high == end) high else maxOf(high, from.getBottom(density), end)
    }

    /** Whether it does not slide just now. */
    fun still(density: Density) = now.getBottom(density) == to.getBottom(density)
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun phoneKeyboard(): PhoneKeyboard {
    val (now, from, to) = Triple(WindowInsets.ime, WindowInsets.imeAnimationSource, WindowInsets.imeAnimationTarget)
    return remember(now, from, to) { PhoneKeyboard(now, from, to) }
}

/** Whether the phone's keyboard takes its room of the page. It changes once when that opens or closes, not all the way. */
@Composable
internal fun keyboardOpen(): Boolean {
    val keyboard = phoneKeyboard()
    val density = LocalDensity.current
    val open by remember(keyboard, density) {
        derivedStateOf { keyboard.high(density) >= with(density) { KEYBOARD.roundToPx() } }
    }
    return open
}

/**
 * Whether there is a keyboard to hide, also one that takes no room as it floats or is a thin strip. Android says
 * so from the first step of a slide on, before anything of it is there: that counts once it stands still.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun keyboardVisible(): Boolean {
    val keyboard = phoneKeyboard()
    val density = LocalDensity.current
    val still by remember(keyboard, density) { derivedStateOf { keyboard.still(density) } }
    return keyboardOpen() || WindowInsets.isImeVisible && still
}
