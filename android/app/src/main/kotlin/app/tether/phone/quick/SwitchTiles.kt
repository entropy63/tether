package app.tether.phone.quick

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import app.tether.phone.MainActivity
import app.tether.phone.TetherApp
import app.tether.phone.clip.ClipService
import app.tether.phone.ui.StopWords
import app.tether.phone.ui.sayStopped
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/** How a tile looks: its state and the line under its name. */
data class Face(val state: Int, val says: String)

fun syncFace(on: Boolean) = if (on) Face(Tile.STATE_ACTIVE, "On") else Face(Tile.STATE_INACTIVE, "Off")

/** While Tether is stopped in the background. Not greyed: Android would then take no press, and say nothing. */
val stoppedFace = Face(Tile.STATE_INACTIVE, StopWords.TILE)

/** `null` while the PC is being asked. */
fun audioFace(audio: Audio?) = when (audio) {
    Audio.On -> Face(Tile.STATE_ACTIVE, "On")
    Audio.Off -> Face(Tile.STATE_INACTIVE, "Off")
    Audio.NotSetUp -> Face(Tile.STATE_UNAVAILABLE, "Set up on the PC")
    Audio.Away -> Face(Tile.STATE_UNAVAILABLE, "PC not reachable")
    null -> Face(Tile.STATE_UNAVAILABLE, "Checking…")
}

abstract class SwitchTileService : TileService() {
    protected val app get() = application as TetherApp
    protected val stopped get() = app.settings.prefs.value.stopped

    protected fun show(face: Face) {
        qsTile?.apply {
            state = face.state
            subtitle = face.says
            updateTile()
        }
    }

    /** A locked phone is unlocked first: nobody else gets to switch these. */
    protected fun unlocked(action: () -> Unit) {
        if (isLocked) unlockAndRun(action) else action()
    }
}

class SyncTileService : SwitchTileService() {
    private var watching: Job? = null

    override fun onStartListening() {
        watching?.cancel()
        watching = app.scope.launch {
            app.settings.prefs.map { if (it.stopped) stoppedFace else syncFace(it.sync) }.distinctUntilChanged().collect(::show)
        }
    }

    override fun onStopListening() {
        watching?.cancel()
    }

    override fun onClick() {
        if (stopped) return sayStopped(app)
        val turn = !app.switches.syncOn()
        unlocked {
            app.switches.setSync(turn)
            show(syncFace(turn))
            // Should Android not let the service start from here, the open app starts it.
            if (turn && !ClipService.start(this)) openTether()
        }
    }

    // The deprecated call is the only one before Android 14.
    @SuppressLint("StartActivityAndCollapseDeprecated")
    @Suppress("DEPRECATION")
    private fun openTether() {
        val intent = Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startActivityAndCollapse(PendingIntent.getActivity(this, 2, intent, PendingIntent.FLAG_IMMUTABLE))
        } else {
            startActivityAndCollapse(intent)
        }
    }
}

class AudioTileService : SwitchTileService() {
    private var shown: Audio? = null
    /** The PC that [shown] is about: a press is meant for that one. */
    private var of: String? = null
    private var asking: Job? = null

    // Looking at the panel is no reason to ask the PC then.
    override fun onStartListening() = if (stopped) show(stoppedFace) else ask(null)

    override fun onClick() {
        if (stopped) return sayStopped(app)
        val turn = when (shown) {
            Audio.On -> false
            Audio.Off -> true
            else -> return
        }
        val pc = of
        unlocked { ask(turn, pc) }
    }

    private fun ask(turn: Boolean?, pc: String? = app.pcs.current.value?.id) {
        // A switch under way is not cut off by the panel being looked at again.
        if (asking?.isActive == true && turn == null) return
        put(null)
        of = pc
        asking = app.scope.launch { put(app.switches.audio(turn, pc)) }
    }

    private fun put(audio: Audio?) {
        shown = audio
        show(audioFace(audio))
    }
}
