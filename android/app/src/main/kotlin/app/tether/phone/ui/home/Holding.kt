package app.tether.phone.ui.home

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.changedToUpIgnoreConsumed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback

/**
 * A box on Home. Held where it has nothing to press, it leads to "Edit Home". Whoever holds one of its buttons
 * most likely wants that too: the button is not pressed then, however the finger leaves it.
 */
@Composable
internal fun Modifier.holding(edit: () -> Unit): Modifier {
    val open by rememberUpdatedState(edit)
    val haptic = LocalHapticFeedback.current
    return pointerInput(Unit) {
        awaitEachGesture {
            // Before the buttons, to be able to keep the end of it from them.
            val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            // And after them: did one of them take it?
            val button = awaitPointerEvent(PointerEventPass.Main).changes.any { it.id == down.id && it.isConsumed }
            val ended = withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) { stillUntilUp(down) }
            if (ended != null) return@awaitEachGesture
            if (!button) {
                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                open()
            }
            stillUntilUp(down).takeIf { it.changedToUpIgnoreConsumed() }?.consume()
        }
    }
}

/** What lets [down] go, or what ends its standing still. */
private suspend fun AwaitPointerEventScope.stillUntilUp(down: PointerInputChange): PointerInputChange {
    while (true) {
        val event = awaitPointerEvent(PointerEventPass.Initial)
        val it = event.changes.firstOrNull { it.id == down.id } ?: return event.changes.first()
        val far = (it.position - down.position).getDistance() > viewConfiguration.touchSlop
        if (it.changedToUpIgnoreConsumed() || far || event.changes.size > 1) return it
    }
}
