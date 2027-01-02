package app.tether.phone.ui.setup

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.LocalView
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.tether.phone.R
import app.tether.phone.ui.ConfirmSheet
import app.tether.phone.ui.ThisDevice

/** The pairing screen driven by a [PairingController], with its "are you sure" sheet. */
@Composable
fun PairingFlow(
    controller: PairingController,
    /** The PC paired now, which a new one would replace. */
    currentPc: String?,
    localNetwork: Permission,
    camera: Permission,
    allowLocalNetwork: () -> Unit,
    allowCamera: () -> Unit,
    back: (() -> Unit)? = null,
    preview: (@Composable BoxScope.() -> Unit)? = null,
) {
    val state by controller.state.collectAsStateWithLifecycle()
    val waiting = state is PairState.Waiting

    // The person has walked over to the PC: do not let the screen go dark meanwhile.
    val view = LocalView.current
    DisposableEffect(waiting) {
        view.keepScreenOn = waiting
        onDispose { view.keepScreenOn = false }
    }

    val leave = back?.let { go ->
        {
            controller.reset()
            go()
        }
    }
    if (leave != null) BackHandler(onBack = leave)
    if (waiting && leave == null) BackHandler(onBack = controller::cancel)

    PairScreen(
        state = state,
        localNetwork = localNetwork,
        camera = camera,
        allowLocalNetwork = allowLocalNetwork,
        allowCamera = allowCamera,
        retry = controller::reset,
        cancel = controller::cancel,
        back = leave,
        preview = preview,
    )

    (state as? PairState.Confirm)?.let { asked ->
        val replacing = currentPc != null
        ConfirmSheet(
            icon = R.drawable.ic_monitor,
            question = if (replacing) "Replace $currentPc with ${asked.pcName}?" else "Pair with ${asked.pcName}?",
            loss = if (replacing) {
                "This ${ThisDevice.word} will stop controlling $currentPc. You then press Allow on the new PC."
            } else {
                "You then press Allow on the PC. Only pair with your own PC."
            },
            action = if (replacing) "Replace" else "Pair",
            onCancel = controller::cancel,
            onConfirm = controller::confirm,
            danger = replacing,
        )
    }
}
