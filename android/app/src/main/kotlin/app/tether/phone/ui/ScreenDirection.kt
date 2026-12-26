package app.tether.phone.ui

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.ActivityInfo
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.LifecycleStartEffect
import java.util.EnumSet
import java.util.WeakHashMap

/** What may be asked of the screen's direction. When both are, the last one here has it. */
private enum class Way(val orientation: Int) {
    Kept(ActivityInfo.SCREEN_ORIENTATION_LOCKED),
    LyingDown(ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE),
}

/** Who asks what of an activity, and what it had before anyone did. In whatever order they come and go. */
private class Ways(val before: Int) {
    val asked: EnumSet<Way> = EnumSet.noneOf(Way::class.java)
}

private val ways = WeakHashMap<Activity, Ways>()

private fun Activity.ask(way: Way, on: Boolean) {
    val all = ways.getOrPut(this) { Ways(requestedOrientation) }
    if (on) all.asked += way else all.asked -= way
    if (all.asked.isEmpty()) ways.remove(this)
    val wanted = all.asked.maxOrNull()?.orientation ?: all.before
    if (requestedOrientation != wanted) requestedOrientation = wanted
}

private fun Context.activity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.activity()
    else -> null
}

/** The phone is held sideways while this is shown. */
@Composable
internal fun LyingDown() {
    val context = LocalContext.current
    DisposableEffect(context) {
        val activity = context.activity()
        activity?.ask(Way.LyingDown, true)
        onDispose { activity?.ask(Way.LyingDown, false) }
    }
}

/** While this is shown the screen stays as it is, however the phone is turned; not for longer than the app is seen. */
@Composable
internal fun KeptDirection() {
    val context = LocalContext.current
    LifecycleStartEffect(context) {
        val activity = context.activity()
        activity?.ask(Way.Kept, true)
        onStopOrDispose { activity?.ask(Way.Kept, false) }
    }
}
