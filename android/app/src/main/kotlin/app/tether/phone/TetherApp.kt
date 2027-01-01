package app.tether.phone

import android.app.ActivityManager
import android.app.Application
import android.app.UiModeManager
import android.os.SystemClock
import app.tether.phone.apps.AppShelf
import app.tether.phone.apps.AppsFeed
import app.tether.phone.apps.LinkAppsPort
import app.tether.phone.camera.CameraHooks
import app.tether.phone.clip.Clipboard
import app.tether.phone.clip.ClipboardEngine
import app.tether.phone.clip.Notices
import app.tether.phone.data.KeystoreBox
import app.tether.phone.find.AndroidRingDevice
import app.tether.phone.find.LinkRingPort
import app.tether.phone.find.PcTargets
import app.tether.phone.find.PcWait
import app.tether.phone.find.PrefsRingMemory
import app.tether.phone.find.RingLoop
import app.tether.phone.find.Ringer
import app.tether.phone.input.InputSession
import app.tether.phone.input.AndroidMotion
import app.tether.phone.input.LinkInputPort
import app.tether.phone.input.pad.AndroidShaker
import app.tether.phone.input.pad.GamepadPrefs
import app.tether.phone.input.pad.LinkPadPort
import app.tether.phone.input.pad.PadAim
import app.tether.phone.input.pad.PadSession
import app.tether.phone.screen.LinkScreenPort
import app.tether.phone.screen.ScreenPrefs
import app.tether.phone.screen.ScreenSession
import app.tether.phone.ui.screen.ScreenTools
import app.tether.phone.data.PcStore
import app.tether.phone.data.Settings
import app.tether.phone.data.ThemeChoice
import app.tether.phone.link.InviteFeed
import app.tether.phone.link.LinkInvitePort
import app.tether.phone.link.DownloadLook
import app.tether.phone.link.DownloadsCardFeed
import app.tether.phone.link.DownloadsDesk
import app.tether.phone.link.LinkDownloadsPort
import app.tether.phone.link.LinkMixerPort
import app.tether.phone.link.MixerFeed
import app.tether.phone.link.LinkSongPort
import app.tether.phone.link.SongFeed
import app.tether.phone.link.AndroidNetwork
import app.tether.phone.link.AndroidTailscale
import app.tether.phone.link.Dialer
import app.tether.phone.link.Answer
import app.tether.phone.link.NativeLink
import app.tether.phone.link.PcRepository
import app.tether.phone.link.WakeHelper
import app.tether.phone.quick.QuickSwitches
import app.tether.phone.ui.clip.HistoryLock
import app.tether.phone.ui.hasLocalNetwork
import app.tether.phone.ui.pad.GamepadTools
import app.tether.phone.ui.phoneName
import app.tether.phone.ui.setup.PairingController
import app.tether.phone.widget.TetherWidget
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.flow.MutableStateFlow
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
    /** Whether the app's own screen was made since the app started. */
    var opened = false

    /** The page Downloads is on the screen: what finishes is seen there, and no notice says so. */
    @Volatile var downloadsSeen = false

    /** The notice about finished downloads was tapped, and the page is not open yet. */
    val downloadsAsked = MutableStateFlow(false)

    /** Every connection to the PC is made here. */
    val link by lazy {
        Dialer(NativeLink(), AndroidNetwork(this), typed = { store.awayByHand() }, inFront = ::isInFront)
    }
    val repository by lazy {
        PcRepository(
            link = link,
            store = store,
            network = AndroidNetwork(this),
            scope = scope,
            io = Dispatchers.IO,
            clock = SystemClock::elapsedRealtime,
            onRing = { ringer.ring(it) },
            helper = wakeHelper,
            localNetworkAllowed = { hasLocalNetwork(this) },
        )
    }

    /** The other computer at home that can wake the PC. */
    val wakeHelper by lazy { WakeHelper(AndroidTailscale(this)) { store.wakeHelper() } }

    /** "Find my phone". */
    val ringer by lazy { Ringer(AndroidRingDevice(this), PrefsRingMemory(this)) }

    /** The one connection that waits for the PC's calls. */
    val pcWait: PcWait by lazy {
        val network = AndroidNetwork(this)
        val targets = PcTargets(this, store, network)
        PcWait(network, targets::sync, targets::camera) { wait ->
            RingLoop(
                LinkRingPort(link),
                target = wait::target,
                stamp = targets::stamp,
                seen = { ringer.seen },
                ring = { ringer.ring(it) },
                // So that the notification's button follows a pause made on the PC.
                pause = { lastState()?.takeIf { it.audioWatch && wait.holds(PcWait.User.Sync) }?.phoneAudioPaused },
                pauseChanged = { scope.launch { switches.audio() } },
                camera = camera,
                news = {
                    wait.holds(PcWait.User.Sync) && settings.prefs.value.tellDownloads && lastState()?.downloads != null
                },
                finished = { count ->
                    if (!downloadsSeen && settings.prefs.value.sync) {
                        Notices(this).downloads(count, repository.ui.value.pcName)
                    }
                },
            )
        }
    }

    /** This phone as the PC's camera. */
    val camera by lazy { CameraHooks(this, pc = ::lastState) }

    /** What the PC last said, also a while ago. */
    private fun lastState() = repository.ui.value.let { it.state ?: it.lastState }

    /** For one opening of the PC's volume mixer. */
    fun mixerFeed() = MixerFeed(
        LinkMixerPort(link, store, AndroidNetwork(this)) { hasLocalNetwork(this) },
    )

    /** What the PC plays, for one visit to Home. */
    fun songFeed() = SongFeed(
        LinkSongPort(link, store, AndroidNetwork(this)) { hasLocalNetwork(this) },
        SystemClock::elapsedRealtime,
    )

    /** The PC's downloads in short, for one visit to Home. */
    fun downloadsCardFeed() = DownloadsCardFeed(downloadsPort())

    /** For one visit to the page Downloads. */
    fun downloadsDesk() = DownloadsDesk(downloadsPort())

    /** For one link or torrent that is looked at. */
    fun downloadLook() = DownloadLook(downloadsPort())

    private fun downloadsPort() = LinkDownloadsPort(link, store, AndroidNetwork(this)) { hasLocalNetwork(this) }

    /** For one code that another device scans. */
    fun inviteFeed() = InviteFeed(
        LinkInvitePort(link, store, AndroidNetwork(this)) { hasLocalNetwork(this) },
        SystemClock::elapsedRealtime,
    )

    /** What is kept of the PC's apps: their names and icons, and which are pinned. */
    private val appShelf by lazy { AppShelf(File(noBackupFilesDir, "apps"), File(cacheDir, "apps"), store::record) }

    /** For one visit to "Open an app": all it asks the PC goes over a connection of its own. */
    fun appsFeed() = AppsFeed(
        LinkAppsPort(link, store, AndroidNetwork(this)) { hasLocalNetwork(this) },
        appShelf,
        scope,
        Dispatchers.IO,
        SystemClock::elapsedRealtime,
    )

    /** The preview of the PC's screen in "Keys": the video has a connection of its own. */
    val screenTools by lazy {
        val network = AndroidNetwork(this)
        val port = LinkScreenPort(link, store, network) { hasLocalNetwork(this) }
        ScreenTools(
            ScreenPrefs(this), network::metered,
            sizes = { screen -> withContext(Dispatchers.IO) { port.sizes(screen) } },
        ) { decoder, ask ->
            ScreenSession(port, decoder, ask, scope, Dispatchers.IO)
        }
    }

    /** For one visit to the gamepad: it has a session of its own, and nothing of it is there before or after. */
    fun gamepadTools(): GamepadTools {
        val port = LinkPadPort(link, store, AndroidNetwork(this)) { hasLocalNetwork(this) }
        return GamepadTools(
            GamepadPrefs(this),
            session = { rumble -> PadSession(port, rumble) },
            shaker = AndroidShaker(this),
            motion = { rotation -> AndroidMotion(this, PadAim.READ_EVERY, rotation) },
            screen = screenTools,
        )
    }

    /** For one visit to "Keys": input has a session of its own. */
    fun inputSession() = InputSession(
        LinkInputPort(link, store, AndroidNetwork(this)) { hasLocalNetwork(this) },
        scope,
        Dispatchers.IO,
        SystemClock::elapsedRealtime,
    )

    val pairing by lazy {
        PairingController(
            scope,
            { qr ->
                repository.pair(qr, phoneName(this)).also {
                    if (it is Answer.Ok) {
                        ringer.forget()
                        camera.pairingChanged()
                        clipboard.pairingChanged()
                        scope.launch(Dispatchers.IO) { appShelf.tidy() }
                    }
                }
            },
            { repository.cancelPairing() },
        )
    }

    val clipboard: Clipboard by lazy { ClipboardEngine(this) }

    /** The sync switch and the phone's sound, for the app, Quick Settings and the notification. */
    val switches by lazy {
        QuickSwitches(
            syncOn = { settings.prefs.value.sync },
            setSync = { on ->
                settings.setSync(on)
                clipboard.setSync(settings.prefs.value.sync)
            },
            once = repository::once,
        )
    }

    /** "Stop Tether in the background", and "Turn on again". Only the app's own screens do either. */
    fun setStopped(stopped: Boolean, clipboard: Clipboard = this.clipboard) {
        settings.setStopped(stopped)
        clipboard.setSync(settings.prefs.value.sync)
        // A call that runs ends at once.
        camera.switchChanged()
    }

    /** Whether the phone's sound plays on the PC, as the PC last said; `null` if unknown. */
    fun audioOn(): Boolean? = repository.ui.value.let { it.state ?: it.lastState }?.phoneAudioPaused?.not()

    /** Whether the clipboard history has been unlocked since the app came to the front. */
    val historyLock = HistoryLock()

    /** "Remove this PC". Not in a screen's scope: removing the PC takes the screen away. */
    fun removePc() {
        scope.launch {
            ringer.forget()
            camera.pairingChanged()
            repository.forget()
            clipboard.pairingChanged()
            withContext(Dispatchers.IO) { appShelf.tidy() }
        }
    }

    fun setTheme(theme: ThemeChoice) {
        settings.setTheme(theme)
        // So the splash screen and window follow the choice too.
        getSystemService(UiModeManager::class.java).setApplicationNightMode(
            when (theme) {
                ThemeChoice.System -> UiModeManager.MODE_NIGHT_AUTO
                ThemeChoice.Dark, ThemeChoice.Black -> UiModeManager.MODE_NIGHT_YES
                ThemeChoice.Light -> UiModeManager.MODE_NIGHT_NO
            },
        )
        TetherWidget.update(this)
    }
}

/** Whether a screen of Tether is in front. */
private fun isInFront(): Boolean {
    val process = ActivityManager.RunningAppProcessInfo()
    ActivityManager.getMyMemoryState(process)
    return process.importance == ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND
}
