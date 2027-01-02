package app.tether.phone.quick

import android.app.StatusBarManager
import android.content.ComponentName
import android.content.Context
import android.graphics.drawable.Icon
import android.os.Build
import app.tether.phone.R
import app.tether.phone.ui.ThisDevice

enum class QuickTile(val label: Int, val icon: Int, val service: Class<*>) {
    Audio(R.string.quick_audio_tile, R.drawable.ic_headphones, AudioTileService::class.java),
    Sync(R.string.quick_sync_tile, R.drawable.ic_clipboard, SyncTileService::class.java);

    /** As [label], which Android reads itself and which goes by the window when the app does. */
    fun name(context: Context): String = if (this == Audio) "${ThisDevice.title} audio" else context.getString(label)
}

/** Android's own "add this tile?" box; [said] gets one line about how it went. */
fun addTile(context: Context, tile: QuickTile, said: (String) -> Unit) {
    val byHand = "Swipe down twice, tap the pencil, and drag the tile in."
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return said(byHand)
    val name = tile.name(context)
    runCatching {
        context.getSystemService(StatusBarManager::class.java).requestAddTileService(
            ComponentName(context, tile.service),
            name,
            Icon.createWithResource(context, tile.icon),
            context.mainExecutor,
        ) { result ->
            said(
                when (result) {
                    StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ADDED -> "$name added."
                    StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ALREADY_ADDED -> "$name is already there."
                    StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_NOT_ADDED -> "$name was not added."
                    else -> byHand
                },
            )
        }
    }.onFailure { said(byHand) }
}
