package app.tether.phone.ui.clip

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import app.tether.phone.R
import app.tether.phone.clip.Clipboard
import app.tether.phone.ui.Button
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.LocalBottomCover
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers

/** The Clipboard tab: the history, behind the lock when that is switched on. */
@Composable
fun ClipboardTab(
    clipboard: Clipboard,
    lock: HistoryLock,
    check: PhoneCheck,
    lockHistory: Boolean,
    dots: Boolean,
    turnSyncOn: () -> Unit,
    setup: SetupActions,
    modifier: Modifier = Modifier,
    stopped: Boolean = false,
    now: () -> Long = System::currentTimeMillis,
    decodeOn: CoroutineDispatcher = Dispatchers.Default,
) {
    KeepOutOfRecents()
    var secure by remember(check) { mutableStateOf(check.available) }
    // A screen lock may have been set up or taken away in Android's settings.
    LifecycleResumeEffect(check) {
        secure = check.available
        onPauseOrDispose {}
    }
    DisposableEffect(lock) { onDispose { lock.leftTab() } }
    val gate = gate(lockHistory, secure, lock.unlocked)
    if (gate == Gate.Locked) {
        LockScreen(lock, check, modifier)
    } else {
        ClipboardScreen(
            clipboard, dots, check, turnSyncOn, setup, modifier,
            unprotected = gate == Gate.NoScreenLock, stopped = stopped, now = now, decodeOn = decodeOn,
        )
    }
}

@Composable
private fun LockScreen(lock: HistoryLock, check: PhoneCheck, modifier: Modifier) {
    val colors = LocalColors.current
    fun ask(auto: Boolean) {
        if (lock.startAsking(auto)) check.ask("Open clipboard", lock::answered)
    }
    // Asks by itself each time the tab comes to the front, until the answer is no.
    LifecycleResumeEffect(lock) {
        ask(auto = true)
        onPauseOrDispose {}
    }
    Column(modifier.fillMaxSize().padding(horizontal = 24.dp)) {
        Column(
            Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            Spacer(Modifier.height(24.dp))
            Box(
                Modifier
                    .size(104.dp)
                    .clip(CircleShape)
                    .background(colors.card)
                    .border(1.5.dp, colors.line, CircleShape),
                contentAlignment = Alignment.Center,
            ) { Glyph(R.drawable.ic_fingerprint, 58.dp, colors.accent) }
            Label("Clipboard is locked", inter(26f, 750), Modifier.padding(top = 26.dp), align = TextAlign.Center)
            Label(
                "Use your fingerprint or screen lock to open it.",
                inter(15f, 450, 1.4f), Modifier.padding(top = 10.dp), colors.muted, TextAlign.Center,
            )
            Spacer(Modifier.height(24.dp))
        }
        Button(
            { ask(auto = false) },
            Modifier.fillMaxWidth().padding(bottom = maxOf(24.dp, LocalBottomCover.current + 12.dp)).height(56.dp),
            radius = 16.dp,
        ) { Label("Unlock", inter(15f, 800)) }
    }
}
