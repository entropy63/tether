package app.tether.phone.ui

import android.content.Context
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.tether.phone.BuildConfig
import app.tether.phone.Pc
import app.tether.phone.TetherApp
import app.tether.phone.clip.Clipboard
import app.tether.phone.clip.KeptClips
import app.tether.phone.clip.Notices
import app.tether.phone.link.InviteFeed
import app.tether.phone.link.LinkCode
import app.tether.phone.link.LinkUi
import app.tether.phone.link.awayAddresses
import app.tether.phone.link.Phase
import app.tether.phone.quick.addTile
import app.tether.phone.sound.SongListener
import app.tether.phone.ui.apps.AppsTab
import app.tether.phone.ui.clip.CheckResult
import app.tether.phone.ui.clip.ClipboardTab
import app.tether.phone.ui.clip.PhoneCheck
import app.tether.phone.ui.clip.rememberPhoneCheck
import app.tether.phone.ui.clip.rememberSetupActions
import app.tether.phone.ui.home.EditHomeScreen
import app.tether.phone.ui.home.MixerMenu
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeBox
import app.tether.phone.ui.home.CameraLine
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeColumns
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.home.micUi
import app.tether.phone.ui.downloads.DownloadsTab
import app.tether.phone.ui.home.rememberDownloadsCard
import app.tether.phone.ui.home.rememberPcSong
import app.tether.phone.ui.home.shortStatus
import app.tether.phone.ui.home.statusDot
import app.tether.phone.ui.keys.KeysTab
import app.tether.phone.ui.pad.GamepadPage
import app.tether.phone.ui.settings.HelperSaid
import app.tether.phone.ui.settings.helperSaid
import app.tether.phone.ui.settings.SettingsActions
import app.tether.phone.ui.settings.SettingsScreen
import app.tether.phone.ui.settings.rememberCameraSettings
import app.tether.phone.ui.settings.rememberSaveFolder
import app.tether.phone.ui.settings.SettingsUi
import app.tether.phone.ui.settings.addDevice
import app.tether.phone.ui.setup.InvitePage
import app.tether.phone.ui.setup.PairState
import app.tether.phone.ui.setup.PairingFlow
import app.tether.phone.ui.setup.Permission
import app.tether.phone.ui.setup.PermissionsScreen
import app.tether.phone.ui.setup.Scanner
import app.tether.phone.ui.stats.StatsTab
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.widget.SmallWidgets
import app.tether.phone.widget.TetherWidget
import app.tether.phone.widget.WidgetButtons
import app.tether.phone.widget.requestWidget
import app.tether.phone.widget.widgetsPlaced
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What the person calls this phone, for the PC's list of paired phones. */
fun phoneName(context: Context): String =
    Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)
        ?.takeIf { it.isNotBlank() } ?: Build.MODEL

private enum class Screen { Home, Apps, Pad, Downloads, Clipboard, Keys, Stats, Settings, PairAgain, AddDevice }

@Composable
fun AppRoot(app: TetherApp, clipboard: Clipboard = app.clipboard, check: PhoneCheck = rememberPhoneCheck()) =
    CompositionLocalProvider(LocalRoom provides rememberRoom()) { Root(app, clipboard, check) }

@Composable
private fun Root(app: TetherApp, clipboard: Clipboard, check: PhoneCheck) {
    val pc by app.pcs.current.collectAsStateWithLifecycle()
    val localNetwork = rememberLocalNetwork(onChange = { app.pcs.current.value?.repository?.refresh() })
    val camera = rememberCamera()
    val notifications = rememberNotifications()
    val screen = rememberSaveable { mutableStateOf(Screen.Home) }
    val homeScroll = rememberScrollState()

    // Here and not on the pairing screen: the first pairing takes that screen away.
    val pairState by app.pairing.state.collectAsStateWithLifecycle()
    LaunchedEffect(pairState) {
        if (pairState == PairState.Paired) {
            screen.value = Screen.Home
            app.pairing.reset()
        }
    }

    // All that is asked, answered or half done belongs to one PC, and goes with it.
    key(pc?.id) {
        PcRoot(app, pc, clipboard, check, screen, homeScroll, localNetwork, camera, notifications)
    }
}

/** While no PC is paired. */
private val NotLinked = MutableStateFlow(LinkUi())

/** The app for [pc], or the way to pair one. Another PC gets another of these. */
@Composable
private fun PcRoot(
    app: TetherApp,
    pc: Pc?,
    clipboard: Clipboard,
    check: PhoneCheck,
    onScreen: MutableState<Screen>,
    homeScroll: ScrollState,
    localNetwork: PermissionControl,
    camera: PermissionControl,
    notifications: PermissionControl,
) {
    var screen by onScreen
    val prefs by app.settings.prefs.collectAsStateWithLifecycle()
    val link by (pc?.repository?.ui ?: NotLinked).collectAsStateWithLifecycle()
    val context = LocalContext.current
    // Looked at again whenever the window is back, for example from the "add widget" box.
    var widgets by remember { mutableIntStateOf(widgetsPlaced(context)) }
    var small by remember { mutableStateOf(SmallWidgets.placed(app)) }
    val focused = LocalWindowInfo.current.isWindowFocused
    LaunchedEffect(focused, prefs.smallWidgets) {
        widgets = widgetsPlaced(context)
        small = SmallWidgets.placed(app)
    }
    var screenLock by remember { mutableStateOf(check.available) }
    // It may have been set up or taken away in Android's settings.
    var songAllowed by remember { mutableStateOf(SongListener.allowed(context)) }
    LifecycleResumeEffect(check) {
        screenLock = check.available
        songAllowed = SongListener.allowed(context)
        onPauseOrDispose {}
    }
    var mixerOpen by rememberSaveable { mutableStateOf(false) }
    /** The code on "Add a phone or tablet". Not kept: rebuilt from nothing, the app shows no code. */
    var invite by remember { mutableStateOf<InviteFeed?>(null) }
    /** The rows of "Keys" are being arranged. */
    var arranging by rememberSaveable { mutableStateOf(false) }
    /** The boxes of Home are. */
    var editing by rememberSaveable { mutableStateOf(false) }
    /** The screen's direction when the air mouse was switched on; `null` while it is off, as each time the app starts. */
    var airMouse by remember { mutableStateOf<Int?>(null) }

    var notice by remember { mutableStateOf<String?>(null) }
    var awayByHand by remember { mutableStateOf(pc?.store?.awayByHand().orEmpty()) }
    var wakeHelper by remember { mutableStateOf(pc?.store?.wakeHelper().orEmpty()) }
    var helperSaid by remember { mutableStateOf<HelperSaid?>(null) }
    /** Goes up with every Save; 0 asks nothing. */
    var helperAsked by remember { mutableIntStateOf(0) }
    LaunchedEffect(helperAsked) {
        if (helperAsked == 0 || pc == null) return@LaunchedEffect
        helperSaid = HelperSaid.Asking
        val answer = withContext(Dispatchers.IO) { pc.wakeHelper.look() }
        helperSaid = helperSaid(answer, pc.repository.ui.value.pcName)
    }
    LaunchedEffect(pc) {
        pc?.repository?.problems?.collect {
            notice = when (it) {
                LinkCode.Unreachable -> "Cannot reach the PC."
                LinkCode.NotHome ->
                    "Wake only works on your home Wi-Fi. A sleeping PC can't be woken from outside. " +
                        "Settings can add another computer for it."
                LinkCode.NoHelper -> "Your other computer can't be reached. Is Tailscale on?"
                LinkCode.NoNetwork -> "No network."
                else -> "The PC could not do that."
            }
        }
    }
    LaunchedEffect(notice) {
        if (notice != null) {
            delay(4_000)
            notice = null
        }
    }

    val unpaired = pc == null || link.phase == Phase.NotPaired
    val typing = keyboardOpen()
    val onKeys = !unpaired && screen == Screen.Keys
    val onHome = !unpaired && screen == Screen.Home
    // What it said is old when Settings is opened again.
    LaunchedEffect(screen) {
        if (screen != Screen.Settings) {
            helperAsked = 0
            helperSaid = null
        }
    }
    // Leaving the tab ends it; turning the phone or coming back to the app does not.
    LaunchedEffect(onKeys) { if (!onKeys) arranging = false }
    LaunchedEffect(onHome) { if (!onHome) editing = false }
    // Back from the apps or the gamepad, Home is where their row is; from anywhere else it begins at its top.
    LaunchedEffect(screen) {
        if (screen != Screen.Home && screen != Screen.Apps && screen != Screen.Pad && screen != Screen.Downloads) homeScroll.scrollTo(0)
    }
    // Not for this phone, or not any more: another PC, or its right was taken away.
    if (screen == Screen.Apps && (unpaired || link.state?.apps == false)) {
        LaunchedEffect(Unit) { screen = Screen.Home }
    }
    val downloadsAsked by app.downloadsAsked.collectAsStateWithLifecycle()
    if (downloadsAsked) {
        LaunchedEffect(Unit) {
            app.downloadsAsked.value = false
            if (!unpaired) screen = Screen.Downloads
        }
    }
    // Switched off on the PC, the page itself says so.
    if (screen == Screen.Downloads && unpaired) {
        LaunchedEffect(Unit) { screen = Screen.Home }
    }
    // The gamepad stays without that right: it says itself how to get it back. Removed on the PC, Home does.
    if (screen == Screen.Pad && (unpaired || link.phase == Phase.Forgotten)) {
        LaunchedEffect(Unit) { screen = Screen.Home }
    }
    if (screen == Screen.AddDevice && (unpaired || link.phase == Phase.Forgotten || invite == null)) {
        LaunchedEffect(Unit) { screen = Screen.Settings }
    }
    // Lasting access for another device: only whoever unlocks this phone gives that, each time.
    fun addDevice() {
        if (!check.available) return
        check.ask("Add a phone or tablet") {
            if (it == CheckResult.Passed && pc != null) {
                invite = pc.inviteFeed()
                screen = Screen.AddDevice
            }
        }
    }
    val room = LocalRoom.current
    // At the side the bar takes no height. On a phone lying down the keyboard leaves it too little.
    val bare = if (room.rail) typing && room.low else typing || arranging && onKeys || editing && onHome
    // The pages under the bar run to the bottom edge; everything else stays clear of it.
    val underBar = !room.rail && !unpaired && screen != Screen.PairAgain && screen != Screen.AddDevice && !bare
    val sides = if (underBar) WindowInsetsSides.Horizontal + WindowInsetsSides.Top
    else WindowInsetsSides.Horizontal + WindowInsetsSides.Vertical
    Box(
        Modifier
            .fillMaxSize()
            .background(LocalColors.current.window)
            .windowInsetsPadding(WindowInsets.safeDrawing.only(sides)),
    ) {
        when {
            unpaired && !prefs.setupSeen -> PermissionsScreen(
                localNetwork = localNetwork.state,
                camera = camera.state,
                allowLocalNetwork = localNetwork.allow,
                allowCamera = camera.allow,
                next = app.settings::setSetupSeen,
                notifications = notifications.state,
                allowNotifications = notifications.allow,
                modifier = Modifier.oneColumn(),
            )

            pc == null || unpaired || screen == Screen.PairAgain -> Box(Modifier.oneColumn()) {
                PairingFlow(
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
            }

            screen == Screen.AddDevice -> {
                fun close() {
                    screen = Screen.Settings
                    invite = null
                }
                BackHandler { close() }
                invite?.let { InvitePage(it, SystemClock::elapsedRealtime, again = ::addDevice, close = ::close) }
            }

            // It covers everything: there is nothing to be composed under it.
            screen == Screen.Pad -> GamepadPage(
                remember { pc.gamepadTools() },
                link.pcName,
                may = link.state?.gamepad,
                sees = link.state?.screen ?: (link.lastState?.screen == true),
                p1440 = link.lastState?.p1440 == true,
            ) {
                screen = Screen.Home
                // The gamepad may have heard before the link that this phone was removed.
                pc.repository.refresh()
            }

            else -> {
                val repository = pc.repository
                BackHandler(screen != Screen.Home) { screen = Screen.Home }
                val access by clipboard.access.collectAsStateWithLifecycle()
                val copy by clipboard.copyCheck.collectAsStateWithLifecycle()
                val setup = rememberSetupActions(logAgain = clipboard::allowLogs, changed = clipboard::refreshAccess)
                // Turning a protection off asks first, or the lock could simply be switched away.
                fun unlessOff(title: String, on: Boolean, apply: (Boolean) -> Unit) {
                    if (on || !check.available) {
                        apply(on)
                    } else {
                        check.ask(title) { if (it == CheckResult.Passed) apply(false) }
                    }
                }
                // Whoever only holds the phone must not get the history sent to a PC of
                // theirs, so with the lock on, another pairing starts with the lock.
                fun ownerFirst(title: String, action: () -> Unit) {
                    if (!prefs.lockHistory || !check.available) {
                        action()
                    } else {
                        check.ask(title) { if (it == CheckResult.Passed) action() }
                    }
                }
                fun setSync(on: Boolean) {
                    app.settings.setSync(on)
                    clipboard.setSync(app.settings.prefs.value.sync)
                }
                fun setStopped(stopped: Boolean) = app.setStopped(stopped, clipboard)
                val cameraSettings = rememberCameraSettings(app.camera, prefs, link)
                val saveFolder = rememberSaveFolder(clipboard, prefs.saveIn, shown = screen == Screen.Settings)
                var tileSaid by remember { mutableStateOf<String?>(null) }
                val revision by clipboard.revision.collectAsStateWithLifecycle()
                val kept by produceState(KeptClips(), screen, revision) {
                    if (screen == Screen.Settings) value = clipboard.kept()
                }
                val scope = rememberCoroutineScope()
                // A person who deletes passwords has to know when they are still there.
                fun orSay(why: String, action: suspend () -> Boolean) {
                    scope.launch { if (!action()) Toast.makeText(context, why, Toast.LENGTH_LONG).show() }
                }
                fun deleteKept(after: Boolean) = ownerFirst("Delete the old clipboard") {
                    orSay("Could not delete it. Try again.") { clipboard.deleteKept(after) }
                }

                WithBottomBar(
                    selected = when (screen) {
                        Screen.Home, Screen.Apps, Screen.Pad, Screen.Downloads -> Tab.Home
                        Screen.Clipboard -> Tab.Clipboard
                        Screen.Keys -> Tab.Keys
                        Screen.Stats -> Tab.Stats
                        Screen.Settings -> Tab.Settings
                        Screen.PairAgain, Screen.AddDevice -> null
                    },
                    onSelect = {
                        // At the side the bar stays meanwhile: the tab one is on leads back to its page.
                        editing = false
                        arranging = false
                        screen = when (it) {
                            Tab.Home -> Screen.Home
                            Tab.Clipboard -> Screen.Clipboard
                            Tab.Keys -> Screen.Keys
                            Tab.Stats -> Screen.Stats
                            Tab.Settings -> Screen.Settings
                        }
                    },
                    // The keyboard needs the room, and so does arranging.
                    bar = !bare,
                    // With one PC there is none to choose, and no page yet that shows several.
                    pc = BarPc(link.pcName.ifBlank { "Your PC" }, shortStatus(link), statusDot(link)),
                ) {
                    // The one for the width the page has now.
                    val home = prefs.home.of(homeColumns())
                    when (screen) {
                        Screen.Settings -> SettingsScreen(
                            SettingsUi(
                                awayFromPc = pc.store.record()?.let(::awayAddresses).orEmpty(),
                                awayByHand = awayByHand,
                                wakeHelper = wakeHelper,
                                helperSaid = helperSaid,
                                theme = prefs.theme,
                                widgetButtons = prefs.widgetButtons,
                                pcName = link.pcName,
                                phase = link.phase,
                                pairedAt = pc.store.pairedAt(),
                                version = BuildConfig.VERSION_NAME,
                                localNetworkMissing = localNetwork.state != Permission.Allowed,
                                sync = prefs.syncSwitch,
                                stopped = prefs.stopped,
                                dots = prefs.dots,
                                lockHistory = prefs.lockHistory,
                                screenLock = screenLock,
                                access = access,
                                copy = copy,
                                widgetsPlaced = widgets,
                                smallWidgets = small,
                                pcSound = prefs.pcSound,
                                pcSong = prefs.pcSong,
                                songAllowed = songAllowed,
                                tellDownloads = prefs.tellDownloads.takeIf { (link.state ?: link.lastState)?.downloads != null },
                                tileSaid = tileSaid,
                                addDevice = addDevice(link, screenLock),
                                wideSound = home.isWide(HomeBox.Sound),
                                saveFolder = saveFolder.ui,
                                camera = cameraSettings.ui,
                                kept = kept,
                            ),
                            SettingsActions(
                                checkCopies = clipboard::allowLogs,
                                tryOtherWays = clipboard::tryOtherWays,
                                addWidget = { requestWidget(context) },
                                addSmall = { kind, chosen -> SmallWidgets.request(context, kind, chosen) },
                                changeSmall = { id, chosen -> SmallWidgets.choose(app, id, chosen) },
                                theme = app::setTheme,
                                toggleWidgetButton = {
                                    app.settings.setWidgetButtons(WidgetButtons.toggle(prefs.widgetButtons, it))
                                    TetherWidget.update(app)
                                },
                                goBack = {
                                    ownerFirst("Put the old clipboard back") {
                                        orSay("Could not put it back. Try again.") { clipboard.goBack() }
                                    }
                                },
                                deleteKept = ::deleteKept,
                                removePc = {
                                    ownerFirst("Remove this PC") {
                                        screen = Screen.Home
                                        app.pairing.reset()
                                        app.removePc(pc)
                                    }
                                },
                                allowLocalNetwork = localNetwork.allow,
                                sync = ::setSync,
                                stop = ::setStopped,
                                pcSound = { on ->
                                    app.settings.setPcSound(on)
                                    clipboard.setPcSound(on)
                                },
                                pcSong = { on ->
                                    app.settings.setPcSong(on)
                                    clipboard.songChanged()
                                    if (on && !songAllowed) SongListener.openSettings(context)
                                },
                                tellDownloads = { on ->
                                    app.settings.setTellDownloads(on)
                                    clipboard.tellDownloadsChanged()
                                },
                                saveFolder = saveFolder.actions,
                                camera = cameraSettings.actions,
                                dots = { on -> unlessOff("Show passwords", on, app.settings::setDots) },
                                lockHistory = { on -> unlessOff("Turn off the lock", on, app.settings::setLockHistory) },
                                setup = setup,
                                addDevice = ::addDevice,
                                editHome = {
                                    screen = Screen.Home
                                    editing = true
                                },
                                wideSound = { app.settings.setHome(home.resized(HomeBox.Sound, it)) },
                                addTile = { tile -> addTile(context, tile) { tileSaid = it } },
                                saveAway = { address ->
                                    pc.store.saveAwayByHand(address)
                                    awayByHand = address
                                    repository.refresh()
                                    clipboard.networkChanged()
                                },
                                saveHelper = { address ->
                                    pc.store.saveWakeHelper(address)
                                    wakeHelper = address
                                    helperSaid = null
                                    when {
                                        address.isEmpty() -> helperAsked = 0
                                        // Android would let the question run into nothing.
                                        localNetwork.state != Permission.Allowed -> {
                                            helperAsked = 0
                                            helperSaid = HelperSaid.NotAllowed
                                        }
                                        else -> helperAsked++
                                    }
                                },
                            ),
                            Modifier.oneColumn(),
                        )

                        Screen.Clipboard -> ClipboardTab(
                            clipboard, app.historyLock, check,
                            lockHistory = prefs.lockHistory,
                            dots = prefs.dots,
                            turnSyncOn = { if (prefs.stopped) setStopped(false) else setSync(true) },
                            stopped = prefs.stopped,
                            setup = setup,
                            modifier = Modifier.oneColumn(),
                        )

                        Screen.Keys -> KeysTab(
                            link, pc::inputSession, lostLink = repository::refresh, screen = pc.screenTools,
                            run = repository::send,
                            arranging = arranging,
                            arrange = { arranging = it },
                            airDirection = airMouse,
                            switchAir = { airMouse = it },
                        )

                        Screen.Stats -> StatsTab(link, repository::stats)

                        Screen.Apps -> AppsTab(link, pc::appsFeed) { screen = Screen.Home }

                        Screen.Downloads -> {
                            LifecycleStartEffect(app) {
                                app.downloadsSeen = true
                                Notices(app).cancelDownloads()
                                onStopOrDispose { app.downloadsSeen = false }
                            }
                            DownloadsTab(link, pc::downloadsDesk, pc::downloadLook) { screen = Screen.Home }
                        }

                        else -> {
                            // Not asked for while its box is taken off Home.
                            val song = rememberPcSong(
                                link.phase == Phase.Online && link.state?.song == true && home.shows(HomeBox.Sound),
                                pc::songFeed,
                            )
                            val downloads = rememberDownloadsCard(
                                link.phase == Phase.Online && link.state?.downloads == true && home.shows(HomeBox.Downloads),
                                pc::downloadsCardFeed,
                            )
                            if (editing) EditHomeScreen(
                                homeUi(link), prefs.home, app.settings::setHome,
                                done = { editing = false },
                                phoneName = remember { phoneName(context) },
                                clock = SystemClock::elapsedRealtime,
                                song = song,
                                downloads = downloads,
                            ) else HomeScreen(
                                ui = homeUi(link),
                                actions = HomeActions(
                                    wake = repository::wake,
                                    run = repository::send,
                                    pairAgain = { ownerFirst("Pair again") { screen = Screen.PairAgain } },
                                    allowLocalNetwork = localNetwork.allow,
                                    mixer = { mixerOpen = true },
                                    apps = { screen = Screen.Apps },
                                    gamepad = { screen = Screen.Pad },
                                    downloads = { screen = Screen.Downloads },
                                    edit = { editing = true },
                                    turnOn = { setStopped(false) },
                                ),
                                clock = SystemClock::elapsedRealtime,
                                phoneName = remember { phoneName(context) },
                                notice = notice,
                                stopped = prefs.stopped,
                                scroll = homeScroll,
                                layouts = prefs.home,
                                song = song,
                                downloads = downloads,
                                top = { CameraLine(app.camera) },
                            )
                        }
                    }
                }
            }
        }
    }
    if (mixerOpen) {
        // Out of reach, the menu says so itself; it goes only with the pairing or a PC without one.
        if (pc == null || screen != Screen.Home || unpaired || link.state?.mixer == false) {
            LaunchedEffect(Unit) { mixerOpen = false }
        } else {
            MixerMenu(
                link.pcName, pc::mixerFeed, pc.repository::sendQuietly,
                micUi(link), pc.repository::send, notice, link.failures,
            ) { mixerOpen = false }
        }
    }
}
