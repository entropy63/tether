package app.tether.phone

import android.os.SystemClock
import app.tether.phone.apps.AppsFeed
import app.tether.phone.apps.LinkAppsPort
import app.tether.phone.camera.LinkCameraPort
import app.tether.phone.data.PcEntry
import app.tether.phone.data.PcStore
import app.tether.phone.data.SecretBox
import app.tether.phone.find.PcTargets
import app.tether.phone.input.AndroidMotion
import app.tether.phone.input.InputSession
import app.tether.phone.input.LinkInputPort
import app.tether.phone.input.pad.AndroidShaker
import app.tether.phone.input.pad.GamepadPrefs
import app.tether.phone.input.pad.LinkPadPort
import app.tether.phone.input.pad.PadAim
import app.tether.phone.input.pad.PadSession
import app.tether.phone.link.AndroidNetwork
import app.tether.phone.link.AndroidTailscale
import app.tether.phone.link.Answers
import app.tether.phone.link.Dialer
import app.tether.phone.link.DownloadLook
import app.tether.phone.link.DownloadsCardFeed
import app.tether.phone.link.DownloadsDesk
import app.tether.phone.link.InviteFeed
import app.tether.phone.link.Link
import app.tether.phone.link.LinkDownloadsPort
import app.tether.phone.link.LinkInvitePort
import app.tether.phone.link.LinkMixerPort
import app.tether.phone.link.LinkSongPort
import app.tether.phone.link.MixerFeed
import app.tether.phone.link.NetworkGate
import app.tether.phone.link.PcRepository
import app.tether.phone.link.PcState
import app.tether.phone.link.SongFeed
import app.tether.phone.link.WakeHelper
import app.tether.phone.screen.LinkScreenPort
import app.tether.phone.screen.ScreenPrefs
import app.tether.phone.screen.ScreenSession
import app.tether.phone.ui.hasLocalNetwork
import app.tether.phone.ui.pad.GamepadTools
import app.tether.phone.ui.screen.ScreenTools
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File

/**
 * Everything that belongs to one PC. What is made here talks to this PC and never to another: using
 * another PC means using another object, not another address in this one. So whatever was made or asked
 * for before that reaches this PC or nobody.
 *
 * It costs nothing by itself: no connection and no thread before something is asked of it.
 */
class Pc(
    private val app: TetherApp,
    val entry: PcEntry,
    box: SecretBox,
    core: Link,
    gate: NetworkGate,
    onStatusChanged: () -> Unit = {},
) {
    val id get() = entry.id

    val store = PcStore(File(app.noBackupFilesDir, entry.folder), box, onStatusChanged = onStatusChanged)

    /** Every connection to this PC is made here. */
    val link: Link = Dialer(core, AndroidNetwork(app), typed = { store.awayByHand() }, inFront = ::isInFront, gate = gate)

    /** The other computer at home that can wake the PC. */
    val wakeHelper = WakeHelper(AndroidTailscale(app)) { store.wakeHelper() }

    val repository by lazy {
        PcRepository(
            link = link,
            store = store,
            network = AndroidNetwork(app),
            scope = app.scope,
            io = Dispatchers.IO,
            clock = SystemClock::elapsedRealtime,
            onRing = { app.ringer.ring(it, entry) },
            helper = wakeHelper,
            localNetworkAllowed = ::allowed,
        )
    }

    /** When it may be waited for: "Find my phone" and the rest of that connection. */
    val targets by lazy { PcTargets(app, store, AndroidNetwork(app)) }

    /** As the PC calls itself; `null` if it is not paired any more. */
    fun name(): String? = store.record()?.let(Answers::pcName)

    /** What the PC last said, also a while ago. */
    fun lastState(): PcState? = repository.ui.value.let { it.state ?: it.lastState }

    private fun allowed() = hasLocalNetwork(app)
    private fun network() = AndroidNetwork(app)

    /** For one opening of the PC's volume mixer. */
    fun mixerFeed() = MixerFeed(LinkMixerPort(link, store, network(), ::allowed))

    /** What the PC plays, for one visit to Home. */
    fun songFeed() = SongFeed(LinkSongPort(link, store, network(), ::allowed), SystemClock::elapsedRealtime)

    /** The PC's downloads in short, for one visit to Home. */
    fun downloadsCardFeed() = DownloadsCardFeed(downloadsPort())

    /** For one visit to the page Downloads. */
    fun downloadsDesk() = DownloadsDesk(downloadsPort())

    /** For one link or torrent that is looked at. */
    fun downloadLook() = DownloadLook(downloadsPort())

    private fun downloadsPort() = LinkDownloadsPort(link, store, network(), ::allowed)

    /** For one code that another device scans. */
    fun inviteFeed() = InviteFeed(LinkInvitePort(link, store, network(), ::allowed), SystemClock::elapsedRealtime)

    /** For one visit to "Open an app": all it asks the PC goes over a connection of its own. */
    fun appsFeed() = AppsFeed(
        LinkAppsPort(link, store, network(), ::allowed),
        app.appShelf,
        id,
        app.scope,
        Dispatchers.IO,
        SystemClock::elapsedRealtime,
    )

    /** The preview of the PC's screen in "Keys": the video has a connection of its own. */
    val screenTools by lazy {
        val network = network()
        val port = LinkScreenPort(link, store, network, ::allowed)
        ScreenTools(
            ScreenPrefs(app, entry.suffix), network::metered,
            sizes = { screen -> withContext(Dispatchers.IO) { port.sizes(screen) } },
        ) { decoder, ask ->
            ScreenSession(port, decoder, ask, app.scope, Dispatchers.IO)
        }
    }

    /** For one visit to the gamepad: it has a session of its own, and nothing of it is there before or after. */
    fun gamepadTools(): GamepadTools {
        val port = LinkPadPort(link, store, network(), ::allowed)
        return GamepadTools(
            GamepadPrefs(app),
            session = { rumble -> PadSession(port, rumble) },
            shaker = AndroidShaker(app),
            motion = { rotation -> AndroidMotion(app, PadAim.READ_EVERY, rotation) },
            screen = screenTools,
        )
    }

    /** For one visit to "Keys": input has a session of its own. */
    fun inputSession() = InputSession(
        LinkInputPort(link, store, network(), ::allowed),
        app.scope,
        Dispatchers.IO,
        SystemClock::elapsedRealtime,
    )

    /** This phone as the camera of this PC. */
    fun cameraPort() = LinkCameraPort(link, store, ::allowed)
}
