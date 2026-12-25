package app.tether.phone.ui.stats

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import app.tether.phone.link.Answer
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcStats
import app.tether.phone.link.Phase
import kotlinx.coroutines.launch

@Composable
fun StatsTab(
    link: LinkUi,
    read: suspend () -> Answer<PcStats>,
    modifier: Modifier = Modifier,
    wallTime: () -> Long = System::currentTimeMillis,
) {
    val state = link.state.takeIf { link.phase == Phase.Online }
    val online = state?.stats == true
    // Gone with the tab: the next visit reads afresh.
    val model = remember { StatsModel(read, wallTime) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(online) {
        // In the tab's own scope: the link coming and going must not stop a reading halfway.
        if (online) scope.launch { model.opened() }
    }
    StatsScreen(
        model.ui,
        online = online,
        needsUpdate = state != null && !state.stats,
        readAgain = { scope.launch { model.readNow() } },
        modifier = modifier,
    )
}
