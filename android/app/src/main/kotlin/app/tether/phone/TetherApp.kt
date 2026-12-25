package app.tether.phone

import android.app.Application
import android.app.UiModeManager
import android.os.SystemClock
import app.tether.phone.clip.Clipboard
import app.tether.phone.clip.ClipboardEngine
import app.tether.phone.data.KeystoreBox
import app.tether.phone.data.PcStore
import app.tether.phone.data.Settings
import app.tether.phone.data.ThemeChoice
import app.tether.phone.link.AndroidNetwork
import app.tether.phone.link.NativeLink
import app.tether.phone.link.PcRepository
import app.tether.phone.ui.hasLocalNetwork
import app.tether.phone.ui.phoneName
import app.tether.phone.ui.setup.PairingController
import app.tether.phone.widget.TetherWidget
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import java.io.File

/**
 * Holds the one of each. Apart from clipboard sync, which has its own service, nothing
 * here starts on its own: no work without a screen or a widget tap.
 */
class TetherApp : Application() {
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    val settings by lazy { Settings(this) }
    val store by lazy {
        PcStore(File(noBackupFilesDir, "pc"), KeystoreBox()).apply {
            onStatusChanged = { TetherWidget.update(this@TetherApp) }
        }
    }
    val repository by lazy {
        PcRepository(
            link = NativeLink(),
            store = store,
            network = AndroidNetwork(this),
            scope = scope,
            io = Dispatchers.IO,
            clock = SystemClock::elapsedRealtime,
            localNetworkAllowed = { hasLocalNetwork(this) },
        )
    }

    val pairing by lazy {
        PairingController(scope, { repository.pair(it, phoneName(this)) }, { repository.cancelPairing() })
    }

    val clipboard: Clipboard by lazy { ClipboardEngine(this) }

    fun setTheme(theme: ThemeChoice) {
        settings.setTheme(theme)
        // So the splash screen and window follow the choice too.
        getSystemService(UiModeManager::class.java).setApplicationNightMode(
            when (theme) {
                ThemeChoice.System -> UiModeManager.MODE_NIGHT_AUTO
                ThemeChoice.Dark -> UiModeManager.MODE_NIGHT_YES
                ThemeChoice.Light -> UiModeManager.MODE_NIGHT_NO
            },
        )
        TetherWidget.update(this)
    }
}
