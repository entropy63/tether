package app.tether.phone.ui

import android.content.Context
import android.view.WindowManager
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/**
 * Whether this is a phone or a tablet, and so what Tether calls it: the one place for that. It goes by the
 * device's own screen, and not by the window: half of a tablet is laid out like a phone, and is still a tablet.
 * For how a page arranges itself there is [LocalRoom].
 */
object ThisDevice {
    var tablet by mutableStateOf(false)
        private set

    /** "phone" or "tablet". */
    val word get() = if (tablet) "tablet" else "phone"

    /** At the beginning of a line. */
    val title get() = if (tablet) "Tablet" else "Phone"

    /** When the app starts, and when its screen becomes another one: a device that folds can be both. */
    fun look(context: Context) {
        val screen = context.getSystemService(WindowManager::class.java).maximumWindowMetrics.bounds
        tablet = isTablet(minOf(screen.width(), screen.height()) / context.resources.displayMetrics.density)
    }
}

/** By the shorter side of the whole screen, in dp, as Android itself does it. */
internal fun isTablet(shorterSide: Float) = shorterSide >= 600
