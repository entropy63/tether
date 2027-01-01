package app.tether.phone.clip

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import app.tether.phone.TetherApp
import app.tether.phone.ui.StopWords
import app.tether.phone.ui.sayStopped

/** The "Send clipboard" tile: the way that works without any special permission. */
class SendTileService : TileService() {
    private val app get() = application as TetherApp
    private val stopped get() = app.settings.prefs.value.stopped

    override fun onStartListening() {
        qsTile?.apply {
            state = Tile.STATE_INACTIVE
            subtitle = if (stopped) StopWords.TILE else null
            updateTile()
        }
    }

    override fun onClick() {
        if (stopped) return sayStopped(app)
        if (isLocked) unlockAndRun(::send) else send()
    }

    // The deprecated call is the only one before Android 14.
    @SuppressLint("StartActivityAndCollapseDeprecated")
    @Suppress("DEPRECATION")
    private fun send() {
        val intent = ReaderActivity.intent(this, explicit = true)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startActivityAndCollapse(
                PendingIntent.getActivity(
                    this,
                    1,
                    intent,
                    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                ),
            )
        } else {
            startActivityAndCollapse(intent)
        }
    }
}
