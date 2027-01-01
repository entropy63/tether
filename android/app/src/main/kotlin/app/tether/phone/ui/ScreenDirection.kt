package app.tether.phone.ui

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.ActivityInfo
import android.view.Surface
import android.view.View
import android.view.WindowManager
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.LifecycleStartEffect
import java.util.WeakHashMap

/** What is asked of the screen's direction, in whatever order it comes and goes. */
private class Asked {
    /** The full preview; it goes first. */
    var lyingDown = false
    /** The air mouse. */
    var kept: Int? = null
}

private val asked = WeakHashMap<Activity, Asked>()

private fun Activity.ask(change: Asked.() -> Unit) {
    val now = asked.getOrPut(this) { Asked() }.apply(change)
    // Else free, and not what it had: that may be from before Android ended the app.
    val wanted = if (now.lyingDown) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
    else now.kept ?: ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
    if (requestedOrientation != wanted) requestedOrientation = wanted
}

internal fun Context.activity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.activity()
    else -> null
}

/** The way the screen is now, as one to ask for later: "as it is" would then mean another. */
internal fun View.screenDirection(): Int {
    // Not the window: in split screen it is wide on an upright phone.
    val screen = context.getSystemService(WindowManager::class.java).maximumWindowMetrics.bounds
    val rotation = display?.rotation ?: Surface.ROTATION_0
    return if (screen.width() > screen.height()) {
        if (rotation == Surface.ROTATION_0 || rotation == Surface.ROTATION_90) ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE
        else ActivityInfo.SCREEN_ORIENTATION_REVERSE_LANDSCAPE
    } else {
        // 270: a tablet, whose own way is lying down.
        if (rotation == Surface.ROTATION_0 || rotation == Surface.ROTATION_270) ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
        else ActivityInfo.SCREEN_ORIENTATION_REVERSE_PORTRAIT
    }
}

/** The phone is held sideways while this is shown. */
@Composable
internal fun LyingDown() {
    val context = LocalContext.current
    DisposableEffect(context) {
        val activity = context.activity()
        activity?.ask { lyingDown = true }
        onDispose { activity?.ask { lyingDown = false } }
    }
}

/** While this is shown the screen is [direction], however the phone is turned; not for longer than the app is seen. */
@Composable
internal fun KeptDirection(direction: Int) {
    val context = LocalContext.current
    LifecycleStartEffect(context, direction) {
        val activity = context.activity()
        activity?.ask { kept = direction }
        onStopOrDispose { activity?.ask { kept = null } }
    }
}
