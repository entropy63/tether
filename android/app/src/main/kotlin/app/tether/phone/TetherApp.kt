package app.tether.phone

import android.app.ActivityManager
import android.app.Application
import android.app.UiModeManager
import android.content.res.Configuration
import app.tether.phone.apps.AppShelf
import app.tether.phone.camera.CameraHooks
import app.tether.phone.clip.Clipboard
import app.tether.phone.clip.ClipboardEngine
import app.tether.phone.clip.Notices
import app.tether.phone.find.AndroidRingDevice
import app.tether.phone.find.LinkRingPort
import app.tether.phone.find.PcWait
import app.tether.phone.find.PrefsRingMemory
import app.tether.phone.find.RingLoop
import app.tether.phone.find.Ringer
import app.tether.phone.screen.ScreenPrefs
import app.tether.phone.data.PcEntry
import app.tether.phone.data.Settings
import app.tether.phone.data.ThemeChoice
import app.tether.phone.link.AndroidNetwork
import app.tether.phone.link.OnceResult
import app.tether.phone.quick.QuickSwitches
import app.tether.phone.ui.clip.HistoryLock
import app.tether.phone.ui.phoneName
import app.tether.phone.ui.setup.PairingController
import app.tether.phone.ui.ThisDevice
import app.tether.phone.widget.TetherWidget
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.MutableStateFlow
import java.io.File

/**
 * Holds the one of each. Apart from clipboard sync, which has its own service, nothing
 * here starts on its own: no work without a screen or a widget tap.
 */
class TetherApp : Application() {
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    val settings by lazy { Settings(this) }
    /** The paired PCs, and everything that belongs to one of them. */
    val pcs by lazy { Pcs(this) }

    override fun onCreate() {
        super.onCreate()
        ThisDevice.look(this)
    }

    /** A device that folds has another screen now. */
    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        ThisDevice.look(this)
    }

    /** Whether the app's own screen was made since the app started. */
    var opened = false

    /** The page Downloads is on the screen: what finishes is seen there, and no notice says so. */
    @Volatile var downloadsSeen = false

    /** The notice about finished downloads was tapped, and the page is not open yet. */
    val downloadsAsked = MutableStateFlow(false)

    /** "Find my phone". */
    val ringer by lazy { Ringer(AndroidRingDevice(this), PrefsRingMemory(this)) }

    /** The one connection that waits for the calls of the PC in use. */
    val pcWait: PcWait by lazy {
        PcWait(
            AndroidNetwork(this),
            sync = { pcs.current.value?.targets?.sync() },
            camera = { pcs.current.value?.targets?.camera() },
        ) { wait -> pcs.current.value?.let { ringLoop(wait, it) } }
    }

    /** For [pc] alone, also in what comes of it after another has taken its place. */
    private fun ringLoop(wait: PcWait, pc: Pc) = RingLoop(
        LinkRingPort(pc.link),
        target = { wait.target(pc.targets::sync, pc.targets::camera) },
        stamp = pc.targets::stamp,
        seen = { ringer.seen(pc.entry) },
        ring = { ringer.ring(it, pc.entry) },
        // So that the notification's button follows a pause made on the PC.
        pause = { pc.lastState()?.takeIf { it.audioWatch && wait.holds(PcWait.User.Sync) }?.phoneAudioPaused },
        pauseChanged = { scope.launch { switches.audio(pc = pc.id) } },
        camera = camera.waitOf(pc),
        news = {
            wait.holds(PcWait.User.Sync) && settings.prefs.value.tellDownloads && pc.lastState()?.downloads != null
        },
        finished = { count ->
            if (!downloadsSeen && settings.prefs.value.sync && pc === pcs.current.value) {
                Notices(this).downloads(count, pc.repository.ui.value.pcName, pc.id)
            }
        },
    )

    /** This phone as the camera of the PC in use. */
    val camera by lazy { CameraHooks(this, pc = { pcs.current.value?.lastState() }) }

    /** What is kept of the PCs' apps: their names and icons, and which are pinned. */
    val appShelf by lazy { AppShelf(File(noBackupFilesDir, "apps"), File(cacheDir, "apps")) { pcs.ids() } }

    val pairing by lazy {
        PairingController(
            scope,
            { code -> pcs.pair(code, phoneName(this)) },
            { pcs.cancelPairing() },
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
            once = { pc, pick ->
                // The PC is settled here, and not looked for again once the press is on its way.
                (if (pc == null) pcs.current.value else pcs.find(pc))?.repository?.once(pick) ?: OnceResult.NotPaired
            },
        )
    }

    /** "Stop Tether in the background", and "Turn on again". Only the app's own screens do either. */
    fun setStopped(stopped: Boolean, clipboard: Clipboard = this.clipboard) {
        settings.setStopped(stopped)
        clipboard.setSync(settings.prefs.value.sync)
        // A call that runs ends at once.
        camera.switchChanged()
    }

    /** Whether the phone's sound plays on the PC in use, as that last said; `null` if unknown. */
    fun audioOn(): Boolean? = pcs.current.value?.lastState()?.phoneAudioPaused?.not()

    /** Whether the clipboard history has been unlocked since the app came to the front. */
    val historyLock = HistoryLock()

    /** "Remove this PC". Not in a screen's scope: removing the PC takes the screen away. */
    fun removePc(pc: Pc) {
        scope.launch { pcs.remove(pc) }
    }

    // What the app has one of, and what it does for the PC in use. Called by [Pcs] on the main thread.

    /** Another PC takes the place of the one in use, or none: that one's connections end at once. */
    internal fun leaves() {
        pcWait.leave()
        camera.leave()
        clipboard.leave()
        // A tap on it would show another PC's page.
        Notices(this).cancelDownloads()
        downloadsAsked.value = false
    }

    /** There is another PC in use, or none. */
    internal fun uses() {
        camera.use()
        pcWait.use()
        clipboard.use()
        tidyShelf()
    }

    /** The PC in use was paired once more. */
    internal fun pairedAgain(pc: Pc) {
        ringer.forget(pc.entry)
        camera.pairingChanged()
        clipboard.pairingChanged()
        tidyShelf()
    }

    /** A PC is paired or removed: what was kept under its place is nobody's. */
    internal fun forgets(entry: PcEntry) {
        ringer.forget(entry)
        if (entry.suffix.isEmpty()) return
        camera.forget(entry)
        ScreenPrefs(this, entry.suffix).forget()
    }

    private fun tidyShelf() {
        scope.launch(Dispatchers.IO) { appShelf.tidy() }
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
internal fun isInFront(): Boolean {
    val process = ActivityManager.RunningAppProcessInfo()
    ActivityManager.getMyMemoryState(process)
    return process.importance == ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND
}
