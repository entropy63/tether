package app.tether.phone.camera

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.VibratorManager
import android.provider.Settings
import androidx.core.content.edit
import app.tether.phone.Pc
import app.tether.phone.TetherApp
import app.tether.phone.data.CameraLocked
import app.tether.phone.data.PcEntry
import app.tether.phone.data.Prefs
import app.tether.phone.find.CameraWait
import app.tether.phone.find.PcWait
import app.tether.phone.link.CameraCall
import app.tether.phone.link.CameraReady
import app.tether.phone.link.PcState
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import java.io.File
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

/** [build]: of Android. [pc]: whose calls [stopped] is about, see [PcEntry.suffix]; the rest is this phone's. */
internal class PrefsCameraMemory(
    context: Context,
    private val build: String = Build.FINGERPRINT,
    private val pc: String = "",
) : CameraMemory {
    private val kept = context.getSharedPreferences("camera", Context.MODE_PRIVATE)

    override var stopped: Long
        get() = kept.getLong("stopped$pc", 0)
        set(value) = kept.edit { putLong("stopped$pc", value) }

    /** That PC is gone. */
    fun forget() = kept.edit { remove("stopped$pc") }

    /** Chosen here, until the PC has heard of it: that is who keeps it. */
    var front: Boolean?
        get() = if (kept.contains("front")) kept.getBoolean("front", true) else null
        set(value) = kept.edit { if (value == null) remove("front") else putBoolean("front", value) }

    /** When the switch was last pressed, until the PC has heard of it. 0: it has. */
    var press: Long
        get() = kept.getLong("press", 0)
        set(value) = kept.edit { putLong("press", value) }

    /** Lenses that did not do 60. Another Android may do better, so it is tried again there. */
    val slow: Set<String>
        get() = if (kept.getString("slow_build", null) == build) kept.getStringSet("slow", null).orEmpty().toSet() else emptySet()

    fun addSlow(lens: String) {
        val all = slow + lens
        kept.edit { putStringSet("slow", all).putString("slow_build", build) }
    }
}

/**
 * This phone as the camera of the PC in use, for the rest of the app: Settings, Home, the service, the wait.
 * Everything goes through here. Nothing of it exists while the switch is off. There is a runner for each PC:
 * a picture, a photo or a "no" goes to the PC that called for it, or to nobody.
 *
 * Whoever changes [Prefs.camera], or what it depends on ("Stop Tether in the background"), calls
 * [switchChanged] after that; once too often does no harm.
 */
class CameraHooks(
    private val app: TetherApp,
    private val runner: (CameraHooks) -> CameraRunner = { androidRunner(it) },
    private val startService: () -> Boolean = { CameraService.start(app) },
    /** What tells the PC in use; it blocks. */
    private val tellSide: () -> (Boolean) -> Boolean = { portOf(app)::side },
    /** What the PC in use last said of itself. */
    private val pc: () -> PcState?,
) : CameraWait {
    private val memory = PrefsCameraMemory(app)
    private val main = Handler(Looper.getMainLooper())
    private val notices = CameraNotices(app)
    val record by lazy { CameraRecord(File(app.noBackupFilesDir, "camera-record.txt")) }

    private val shown = MutableStateFlow(CameraState())
    val state: StateFlow<CameraState> = shown

    private var running: CameraRunner? = null
    /** The PC that was in use is gone, and the next one is not there yet. */
    private var between = false
    @Volatile private var service = false
    /** It has the microphone too. */
    @Volatile private var ears = false
    /** The last call the PC named, which it then does not name again. */
    @Volatile private var seen = 0L

    val switchedOn get() = app.settings.prefs.value.camera

    // The person, in Settings and on Home.

    fun setOn(on: Boolean) {
        app.settings.setCamera(on)
        switchChanged()
    }

    /** "Use this phone": for the PC the same as the switch going on. */
    fun choose() {
        if (!switchedOn) return setOn(true)
        press()
        seen = 0
        app.pcWait.restart()
    }

    private val chosen = MutableStateFlow(memory.front)

    /** The side just chosen here, until the PC's own state says so; `null`: that state is right. */
    val front: StateFlow<Boolean?> = chosen

    private val aside = ThreadPoolExecutor(1, 1, 5, TimeUnit.SECONDS, LinkedBlockingQueue()) {
        Thread(it, "tether-camera-side").apply { isDaemon = true }
    }.apply { allowCoreThreadTimeOut(true) }

    /**
     * The PC keeps it, and says over the video's own connection what to send from now on. If it cannot
     * be reached, the wait tells it once it can.
     */
    fun setFront(front: Boolean) {
        main.removeCallbacks(asThePcSays)
        memory.front = front
        chosen.value = front
        if (pc()?.camera == null) return
        val tell = tellSide()
        val to = app.pcs.current.value
        aside.execute {
            val now = memory.front?.takeIf { uses(to) } ?: return@execute
            if (runCatching { tell(now) }.getOrDefault(false) && uses(to)) sideTold(now)
        }
    }

    override fun side() = memory.front

    override fun sideTold(front: Boolean) {
        if (memory.front != front) return
        memory.front = null
        // Its state is asked for every few seconds; the last one may still say the other.
        main.removeCallbacks(asThePcSays)
        main.postDelayed(asThePcSays, STATE_MS)
    }

    private val asThePcSays = Runnable { if (memory.front == null) chosen.value = null }

    fun setLocked(locked: CameraLocked) = app.settings.setCameraLocked(locked)
    fun setLight(on: Boolean) = app.settings.setCameraLight(on)
    fun setVibrate(on: Boolean) = app.settings.setCameraVibrate(on)

    /** "Microphone for recordings". The PC hears of it at once, also in the middle of a recording. */
    fun setSound(on: Boolean) {
        app.settings.setCameraSound(on)
        soundChanged()
    }

    private fun soundChanged() {
        if (!switchedOn) return
        on(CameraRunner::soundChanged)
        // Once more, so that it takes the microphone or lets go of it.
        if (service) startService()
        app.pcWait.restart()
    }

    fun stop() = on { it.stopPressed() }
    fun flip() = on { running -> (memory.front ?: running.front)?.let { setFront(!it) } }

    /**
     * Looks at the switch and makes everything so. "Stop Tether in the background" is no press of it: turned
     * on again, this device must not take the place of another that was chosen meanwhile.
     */
    fun switchChanged() {
        val on = switchedOn
        val pressed = app.settings.prefs.value.cameraSwitch.let { it != app.settings.cameraWas }
        if (pressed) {
            app.settings.cameraWas = !app.settings.cameraWas
            press()
        }
        if (on) {
            main.removeCallbacks(letGo)
            ensure()
            if (!service && !startService()) serviceStopped()
            if (pressed) app.pcWait.restart()
        } else if (running != null || service || pressed) {
            synchronized(this) { running.also { running = null } }?.off()
            shown.value = CameraState()
            seen = 0
            app.stopService(Intent(app, CameraService::class.java))
            service = false
            ears = false
            notices.show(CameraState(), service = false)
            notices.cancelSign()
            if (memory.press != 0L && !app.settings.prefs.value.stopped) {
                // The wait stays a moment longer, to say that it is off.
                app.pcWait.hold(PcWait.User.Camera)
                app.pcWait.restart()
                main.removeCallbacks(letGo)
                main.postDelayed(letGo, TELL_MS)
                return
            }
        }
        // Stopped, no connection is left, also not for that moment.
        if (!on && (memory.press == 0L || app.settings.prefs.value.stopped)) letGo.run()
    }

    /** So that the PC sees the switch go on, and takes this device. */
    private fun press() {
        memory.press = System.currentTimeMillis().coerceAtLeast(memory.press + 1)
    }

    private val letGo = Runnable { if (!switchedOn) app.pcWait.release(PcWait.User.Camera) }

    private fun ensure(): CameraRunner = synchronized(this) { running ?: runner(this).also { running = it } }

    private fun on(what: (CameraRunner) -> Unit) {
        synchronized(this) { running }?.let(what)
    }

    /** From the runner's thread. */
    fun show(state: CameraState) {
        // After the switch went off: that was shown already, and it may be on again.
        if (synchronized(this) { running } == null || state.notice == Notice.None) return
        shown.value = state
        notices.show(state, service)
        if (!state.on) notices.cancelSign()
    }

    /** The home network was gone for too long: the PC is to name the call again. */
    fun forget(call: Long) {
        if (seen != call) return
        seen = 0
        app.pcWait.restart()
    }

    /** From the runner's thread. The PC hears with the next wait that 60 is no choice for this lens any more. */
    fun cannotHold(lens: String) {
        memory.addSlow(lens)
        found = null
        app.pcWait.restart()
    }

    fun noticeCleared() {
        if (state.value.on) notices.show(state.value, service)
    }

    /** Paired once more: what was wanted before is over. */
    fun pairingChanged() {
        memory.front = null
        chosen.value = null
        called(CameraCall(0))
    }

    /** The PC in use is no longer: what it wanted is over, and its video ends at once. */
    fun leave() {
        memory.front = null
        chosen.value = null
        val old = synchronized(this) {
            between = true
            seen = 0
            running.also { running = null }
        } ?: return
        old.called(CameraCall(0))
        old.off()
    }

    /** There is another, or none. */
    fun use() {
        // One that was asked for in between is still the old PC's.
        synchronized(this) {
            between = false
            running.also { running = null }
        }?.off()
        if (!switchedOn) return
        ensure().run { if (service) started() else lost() }
    }

    private fun uses(pc: Pc?) = synchronized(this) { !between && app.pcs.current.value === pc }

    /** That PC is not paired any more. */
    fun forget(pc: PcEntry) = PrefsCameraMemory(app, pc = pc.suffix).forget()

    /** For the wait for [pc]: once another is used, nothing of it counts, and it is told nothing. */
    fun waitOf(pc: Pc): CameraWait = object : CameraWait {
        override fun ready() = if (uses(pc)) this@CameraHooks.ready() else null
        override fun pressed() = if (uses(pc)) this@CameraHooks.pressed() else 0
        override fun side() = if (uses(pc)) this@CameraHooks.side() else null

        override fun told(press: Long) {
            if (uses(pc)) this@CameraHooks.told(press)
        }

        override fun sideTold(front: Boolean) {
            if (uses(pc)) this@CameraHooks.sideTold(front)
        }

        override fun called(call: CameraCall) = this@CameraHooks.called(call, pc)
    }

    // Android.

    /** [ears]: with the microphone. */
    fun serviceStarted(ears: Boolean) {
        service = true
        val changed = ears != this.ears
        this.ears = ears
        ensure().run {
            started()
            if (changed) soundChanged()
        }
        app.pcWait.hold(PcWait.User.Camera)
    }

    fun serviceStopped() {
        service = false
        ears = false
        if (!switchedOn) return
        ensure().lost()
        app.pcWait.release(PcWait.User.Camera)
    }

    /** Tether is on the screen: the moment in which Android lets the service start. */
    fun appShown() {
        if (!switchedOn) return
        val waits = state.value.notice
        if (!service || waits == Notice.Tap || waits == Notice.Again) startService()
        // Allowed or taken away in Android's settings meanwhile; or the service could not have it before.
        else if (ears != mayHear()) soundChanged()
    }

    /** After a restart of the phone or an update of Tether. */
    fun booted() {
        if (!switchedOn) return
        if (Settings.canDrawOverlays(app)) {
            runCatching {
                app.startActivity(Intent(app, CameraTapActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }
            // A dark or locked screen may have kept it from that.
            main.postDelayed({ if (!service) serviceStopped() }, BOOT_MS)
        } else {
            serviceStopped()
        }
    }

    // The wait.

    override fun ready(): CameraReady? = when {
        switchedOn -> ready(true, seen)
        // Said also when it is off, but only to a PC that can have known it on.
        memory.press != 0L || pc()?.camera != null -> ready(false, 0)
        else -> null
    }

    private fun ready(on: Boolean, seen: Long) = CameraReady(
        on, seen, lenses().toJson(), tablet = app.resources.configuration.smallestScreenWidthDp >= 600,
        photo = true, times = true, sound = mayHear(), mute = !mayHear(),
    )

    @Volatile private var found: Lenses? = null

    /** Asked of Android once. Blocks for a moment. */
    fun lenses(): Lenses = found ?: androidLenses(app) { size, fps -> VideoEncoders.nameFor(size, fps) != null }
        .without(memory.slow)
        // None at all is more likely a camera service that is just starting.
        .also { if (it.all.isNotEmpty()) found = it }

    /** Its picture could not be cut: the PC must not offer to move what does not move. */
    private fun middleOnly(lens: Lens, error: String) {
        record.add(seen, 0, "middle only", error)
        found = found?.run { copy(all = all.map { if (it.id == lens.id) it.copy(wholes = emptyList()) else it }) }
        app.pcWait.restart()
    }

    override fun pressed() = memory.press

    override fun told(press: Long) {
        if (memory.press == press) memory.press = 0
        main.post(letGo)
    }

    override fun called(call: CameraCall) = called(call, app.pcs.current.value)

    private fun called(call: CameraCall, pc: Pc?) {
        if (!switchedOn) return
        // The one of this PC: should another be used from here on, this one is off already.
        val runner = synchronized(this) {
            if (!uses(pc)) return
            seen = call.call
            ensure()
        }
        if (call.call != 0L) {
            // Until the camera's own: between two steps the phone must not fall asleep again.
            app.getSystemService(PowerManager::class.java)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "tether:camera-call").acquire(CALL_MS)
        }
        runner.called(call)
    }

    // What the rows in Settings have to know.

    /** Asked of Android, not guessed: many tablets cannot. */
    val canVibrate by lazy { app.getSystemService(VibratorManager::class.java).defaultVibrator.hasVibrator() }
    fun allowed() = app.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED

    /** For the sound of recordings: as the person wants it and Android allows it. */
    fun mayHear() = prefs().cameraSound && hearingAllowed()
    fun hearingAllowed() = app.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    internal fun prefs(): Prefs = app.settings.prefs.value

    private companion object {
        const val TELL_MS = 5_000L
        const val BOOT_MS = 3_000L
        const val CALL_MS = 3_000L
        const val STATE_MS = 10_000L

        fun portOf(app: TetherApp): CameraPort = app.pcs.current.value?.cameraPort() ?: NoCameraPort

        fun androidRunner(hooks: CameraHooks): CameraRunner {
            val app = hooks.app
            return CameraRunner(
                portOf(app),
                CameraDesk(
                    hooks::lenses,
                    { hooks.prefs().cameraLocked == CameraLocked.Ask },
                    PrefsCameraMemory(app, pc = app.pcs.current.value?.entry?.suffix.orEmpty()),
                ),
                hooks.record,
                eye = { handler, events ->
                    CuttingEye(handler, events, { CameraEye(app, handler, it) }, { GlCutter(handler, it) }, hooks::middleOnly)
                },
                encoder = { handler, events -> VideoEncoder(handler, events) },
                body = { handler, events -> AndroidBody(app, handler, events, hooks::prefs) },
                show = hooks::show,
                forget = hooks::forget,
                cannotHold = hooks::cannotHold,
                mayHear = hooks::mayHear,
                microphone = { events -> Microphone(events, { AndroidMic(app) }, ::AndroidSoundCoder) },
            )
        }
    }
}
