package app.tether.phone.ui

import android.content.Context
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.tether.phone.BuildConfig
import app.tether.phone.TetherApp
import app.tether.phone.link.LinkCode
import app.tether.phone.link.Phase
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.settings.SettingsActions
import app.tether.phone.ui.settings.SettingsScreen
import app.tether.phone.ui.settings.SettingsUi
import app.tether.phone.ui.setup.PairState
import app.tether.phone.ui.setup.PairingFlow
import app.tether.phone.ui.setup.Permission
import app.tether.phone.ui.setup.PermissionsScreen
import app.tether.phone.ui.setup.Scanner
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.widget.TetherWidget
import app.tether.phone.widget.WidgetButtons
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** What the person calls this phone, for the PC's list of paired phones. */
fun phoneName(context: Context): String =
    Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)
        ?.takeIf { it.isNotBlank() } ?: Build.MODEL

private enum class Screen { Home, Settings, PairAgain }

@Composable
fun AppRoot(app: TetherApp) {
    val repository = app.repository
    val prefs by app.settings.prefs.collectAsStateWithLifecycle()
    val link by repository.ui.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val localNetwork = rememberLocalNetwork(onChange = repository::refresh)
    val camera = rememberCamera()
    var screen by rememberSaveable { mutableStateOf(Screen.Home) }

    // Here and not on the pairing screen: the first pairing takes that screen away.
    val pairState by app.pairing.state.collectAsStateWithLifecycle()
    LaunchedEffect(pairState) {
        if (pairState == PairState.Paired) {
            screen = Screen.Home
            app.pairing.reset()
        }
    }

    var notice by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(repository) {
        repository.problems.collect {
            notice = if (it == LinkCode.Unreachable) "Cannot reach the PC." else "The PC could not do that."
        }
    }
    LaunchedEffect(notice) {
        if (notice != null) {
            delay(4_000)
            notice = null
        }
    }

    Box(Modifier.fillMaxSize().background(LocalColors.current.window).safeDrawingPadding()) {
        val unpaired = link.phase == Phase.NotPaired
        when {
            unpaired && !prefs.setupSeen -> PermissionsScreen(
                localNetwork = localNetwork.state,
                camera = camera.state,
                allowLocalNetwork = localNetwork.allow,
                allowCamera = camera.allow,
                next = app.settings::setSetupSeen,
            )

            unpaired || screen == Screen.PairAgain -> PairingFlow(
                controller = app.pairing,
                currentPc = if (unpaired) null else link.pcName,
                localNetwork = localNetwork.state,
                camera = camera.state,
                allowLocalNetwork = localNetwork.allow,
                allowCamera = camera.allow,
                back = if (unpaired) null else ({ screen = Screen.Home }),
                preview = {
                    Scanner { code ->
                        if (localNetwork.state == Permission.Allowed) app.pairing.scanned(code)
                    }
                },
            )

            screen == Screen.Settings -> {
                BackHandler { screen = Screen.Home }
                SettingsScreen(
                    SettingsUi(
                        theme = prefs.theme,
                        widgetButtons = prefs.widgetButtons,
                        pcName = link.pcName,
                        phase = link.phase,
                        pairedAt = app.store.pairedAt(),
                        version = BuildConfig.VERSION_NAME,
                        localNetworkMissing = localNetwork.state != Permission.Allowed,
                    ),
                    SettingsActions(
                        back = { screen = Screen.Home },
                        theme = app::setTheme,
                        toggleWidgetButton = {
                            app.settings.setWidgetButtons(WidgetButtons.toggle(prefs.widgetButtons, it))
                            TetherWidget.update(app)
                        },
                        removePc = {
                            screen = Screen.Home
                            app.pairing.reset()
                            // Not the screen's scope: removing the PC takes this screen away.
                            app.scope.launch { repository.forget() }
                        },
                        allowLocalNetwork = localNetwork.allow,
                    ),
                )
            }

            else -> HomeScreen(
                ui = homeUi(link),
                actions = HomeActions(
                    wake = repository::wake,
                    run = repository::send,
                    settings = { screen = Screen.Settings },
                    pairAgain = { screen = Screen.PairAgain },
                    allowLocalNetwork = localNetwork.allow,
                ),
                clock = SystemClock::elapsedRealtime,
                phoneName = remember { phoneName(context) },
                notice = notice,
            )
        }
    }
}
