package app.tether.phone.ui.settings

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Phase
import app.tether.phone.ui.Button
import app.tether.phone.ui.Label
import app.tether.phone.ui.ThisDevice
import app.tether.phone.ui.Tile
import app.tether.phone.ui.TileTitle
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/** Whether this phone can show a code for another device now, and if not, why. */
enum class AddDevice(private val said: String) {
    Ready("This %s shows a code, and you scan it with the other device. It can then use this PC too."),
    NoLock("Set a screen lock on this %s first. Without one, anyone who holds it could add a device."),
    Away("Works only while this %s is on your home Wi-Fi."),
    Offline("Works only while the PC is connected.");

    val text get() = said.format(ThisDevice.word)
}

/** `null` for a PC that does not know of it. */
fun addDevice(link: LinkUi, screenLock: Boolean): AddDevice? {
    val now = link.state?.invite
    return when {
        (link.state ?: link.lastState)?.invite == null -> null
        !screenLock -> AddDevice.NoLock
        link.phase != Phase.Online || now == null -> AddDevice.Offline
        !now -> AddDevice.Away
        else -> AddDevice.Ready
    }
}

@Composable
fun AddDeviceTile(can: AddDevice, show: () -> Unit) {
    Tile(Modifier.fillMaxWidth()) {
        TileTitle("Add a phone or tablet")
        Label(can.text, inter(12f, 450), color = LocalColors.current.muted)
        if (can == AddDevice.Ready) {
            Button(show, Modifier.padding(top = 12.dp).testTag("add device")) {
                Label("Show the code", inter(13f, 700))
            }
        }
    }
}
