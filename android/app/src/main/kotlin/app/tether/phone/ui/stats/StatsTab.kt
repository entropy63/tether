package app.tether.phone.ui.stats

import android.os.SystemClock
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import app.tether.phone.link.Answer
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcStats
import app.tether.phone.link.Phase

@Composable
fun StatsTab(
    link: LinkUi,
    read: suspend () -> Answer<PcStats>,
    modifier: Modifier = Modifier,
    wallTime: () -> Long = System::currentTimeMillis,
    clock: () -> Long = SystemClock::elapsedRealtime,
) {
    val state = link.state.takeIf { link.phase == Phase.Online }
    val online = state?.stats == true
    val model = remember { StatsModel(read, wallTime, clock) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    // Only while this tab is on the screen: not with the app behind another or the phone locked.
    LaunchedEffect(online, lifecycle) {
        if (online) lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { model.live() }
    }
    StatsScreen(
        model.ui,
        online = online,
        needsUpdate = state != null && !state.stats,
        modifier = modifier,
    )
}
