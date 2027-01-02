package app.tether.phone.link

import app.tether.phone.data.PcStore
import java.io.IOException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.getAndUpdate
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/** The phone's networks, as far as the link cares. */
interface Network {
    /** Is there a Wi-Fi network to use now? Also points the app's sockets at it. */
    fun useWifi(): Boolean

    /** Point the app's sockets back at the default network. */
    fun useDefault() {}

    /** Is there any network at all? */
    fun online(): Boolean = useWifi()

    fun vpn(): Boolean = false

    /** Does data here cost money or count against a limit, as mobile data does? */
    fun metered(): Boolean = false

    /** Is one of these IPv4 addresses on the Wi-Fi's own subnet? */
    fun near(addresses: List<String>): Boolean = true

    /** Call [onChange] when a network comes, goes or takes over, until [stopWatching]. */
    fun watch(onChange: () -> Unit)

    fun stopWatching()
}

enum class Phase {
    NotPaired,
    Connecting,
    Online,
    /** Off, asleep or not answering. */
    Off,
    NoNetwork,
    /** A network, but not the home one, and no away address to try. */
    NoAway,
    /** Android 17's local network permission is missing. */
    NoPermission,
    Waking,
    /** The PC no longer knows this phone. */
    Forgotten,
    WrongPc,
    /** The two apps are too different. */
    Mismatch,
}

data class LinkUi(
    val phase: Phase = Phase.NotPaired,
    val pcName: String = "",
    /** Live state, only while [Phase.Online]. */
    val state: PcState? = null,
    /** The last state seen, which says what this PC can do while it cannot be reached. */
    val lastState: PcState? = null,
    /** When [state] arrived, on the clock given to the repository. */
    val stateAt: Long = 0,
    /** The sound output in use before the one in use now, by its id. */
    val outputBefore: String? = null,
    /** How many commands did not get through. One more, and what they were to set is not so. */
    val failures: Int = 0,
    /** Wake was pressed away from home, and the other computer has not answered yet. */
    val askingHelper: Boolean = false,
)

/** The sound output in use when the PC was last seen, and the one before it, by their ids. */
data class OutputUse(val now: String? = null, val before: String? = null) {
    /** None in use, as for a moment between two, teaches nothing. */
    fun seen(id: String?): OutputUse = if (id == null || id == now) this else OutputUse(id, now)
}

/** What one widget tap came to. */
sealed interface OnceResult {
    data object Done : OnceResult
    data object NotPaired : OnceResult
    data object NoNetwork : OnceResult
    data object NoAway : OnceResult
    /** Waking was asked for away from home. */
    data object NotHome : OnceResult
    /** The other computer that is to wake the PC did not answer. */
    data object NoHelper : OnceResult
    data object NoPermission : OnceResult
    data object Forgotten : OnceResult
    data object CannotDo : OnceResult
    data object Unreachable : OnceResult
}

/**
 * The one place that talks to this PC. At most one session, held only while the app is
 * visible and on a network; [once] makes a short connection for the widget.
 */
class PcRepository(
    private val link: Link,
    private val store: PcStore,
    private val network: Network,
    private val scope: CoroutineScope,
    private val io: CoroutineDispatcher,
    private val clock: () -> Long,
    /** The state seen while the app is visible says the PC is looking for this phone. */
    private val onRing: (Long) -> Unit = {},
    private val helper: Helper = NoHelper,
    private val localNetworkAllowed: () -> Boolean,
) {
    private val mutex = Mutex()
    private val poke = Channel<Unit>(Channel.CONFLATED)
    private var handle: Long? = null
    private var loop: Job? = null
    /** The network changed: the open session may be on one that is gone. */
    @Volatile private var moved = false
    /** Failed tries in a row, which make the next one wait longer. */
    @Volatile private var failures = 0

    @Volatile private var visible = false
    private var wakingUntil: Long? = null
    /** The last call the PC was told this phone rang for. */
    private var answered: Long? = null
    private var forgotten = store.forgotten
    private var used = store.outputUse()
    /** Goes up with every pairing started or cancelled; only the newest may be kept. */
    @Volatile private var pairing = 0

    private val _ui = MutableStateFlow(initialUi())
    val ui: StateFlow<LinkUi> = _ui.asStateFlow()

    private val _problems = MutableSharedFlow<LinkCode>(extraBufferCapacity = 4)
    /** Commands the person gave that did not work. */
    val problems: SharedFlow<LinkCode> = _problems.asSharedFlow()

    private fun initialUi(): LinkUi {
        val record = store.record() ?: return LinkUi()
        return LinkUi(
            phase = if (store.forgotten) Phase.Forgotten else Phase.Connecting,
            pcName = Answers.pcName(record).orEmpty(),
            lastState = store.lastState(),
            outputBefore = used.before,
        )
    }

    fun setVisible(now: Boolean) {
        if (visible == now) return
        visible = now
        if (now) {
            // What was on screen may be old by now.
            _ui.update {
                if (it.phase == Phase.Online) it.copy(phase = Phase.Connecting, state = null) else it
            }
            failures = 0
            network.watch {
                moved = true
                poke.trySend(Unit)
            }
            loop = scope.launch {
                while (true) {
                    mutex.withLock { step() }
                    val wait = when {
                        wakingUntil != null -> WAKE_RETRY_MS
                        _ui.value.phase == Phase.Online -> POLL_MS
                        // A PC that cannot be reached is not asked over and over.
                        else -> RETRY_STEPS_MS[failures++.coerceIn(0, RETRY_STEPS_MS.lastIndex)]
                    }
                    if (withTimeoutOrNull(wait) { poke.receive() } != null) failures = 0
                }
            }
        } else {
            loop?.cancel()
            loop = null
            network.stopWatching()
            scope.launch { mutex.withLock { if (!visible) drop() } }
        }
    }

    /**
     * Another PC is used from now on. The session ends at once, also under a command that is on its
     * way, and one that is just being made ends as soon as it is there.
     */
    fun leave() {
        later?.cancel()
        wakingUntil = null
        setVisible(false)
        handle?.let(link::cut)
    }

    /** Look again at once, for example after a permission was given. */
    fun refresh() {
        poke.trySend(Unit)
    }

    // A blocking native call cannot be cancelled, so a step always runs to its end:
    // otherwise a session opened while the app is being hidden would be lost.
    private suspend fun step() = withContext(NonCancellable) {
        if (store.record() == null) {
            _ui.value = LinkUi()
            return@withContext
        }
        if (forgotten) {
            publish(Phase.Forgotten)
            return@withContext
        }
        if (!localNetworkAllowed()) {
            drop()
            publish(Phase.NoPermission)
            return@withContext
        }
        if (moved) {
            moved = false
            drop()
        }
        if (!network.online()) {
            drop()
            publish(Phase.NoNetwork)
            return@withContext
        }
        val open = handle
        if (open != null) {
            when (val answer = onIo { Answers.state(link.state(open)) }) {
                is Answer.Ok -> {
                    online(answer.value)
                    answerCall(open, answer.value)
                }
                is Answer.Error -> {
                    drop()
                    // One new try before calling it off: the PC may have just closed an idle session.
                    if (answer.code == LinkCode.NotPaired) failed(answer.code) else connect()
                }
            }
        } else {
            connect()
        }
    }

    private suspend fun connect() {
        val identity = onIo { store.identity() }
        val record = store.record()
        if (identity == null || record == null) {
            publish(Phase.NotPaired)
            return
        }
        when (val opened = onIo { Answers.open(link.open(identity, record)) }) {
            is Answer.Error -> failed(opened.code)
            is Answer.Ok -> {
                handle = opened.value.handle
                remember(opened.value.record)
                if (!visible) return
                when (val answer = onIo { Answers.state(link.state(opened.value.handle)) }) {
                    is Answer.Ok -> {
                        online(answer.value)
                        answerCall(opened.value.handle, answer.value)
                    }
                    is Answer.Error -> {
                        drop()
                        failed(answer.code)
                    }
                }
            }
        }
    }

    private fun remember(record: String) {
        // The PC may have a new address, name or network card.
        store.saveRecord(record)
        Answers.pcName(record)?.let { name -> _ui.update { it.copy(pcName = name) } }
    }

    private fun online(state: PcState) {
        wakingUntil = null
        failures = 0
        store.saveLastState(state)
        // Whoever changed it: the phone, a widget or somebody at the PC.
        val use = used.seen(state.outputs.firstOrNull { it.current }?.id)
        if (use != used) {
            used = use
            store.saveOutputUse(use)
        }
        _ui.update {
            it.copy(
                phase = Phase.Online, state = state, lastState = state, stateAt = clock(),
                outputBefore = use.before,
            )
        }
        store.saveStatus(Phase.Online)
    }

    /**
     * Ring if the state seen while the app is visible says the PC is looking for this
     * phone, and tell the PC that it rang: a wait of no seconds naming the number.
     */
    private suspend fun answerCall(session: Long, state: PcState) {
        val call = state.ring ?: return
        if (!visible) return
        onRing(call)
        if (call == answered) return
        answered = call
        onIo { link.waitRing(session, 0, call) }
    }

    private fun failed(code: LinkCode) {
        val phase = when (code) {
            LinkCode.NotPaired -> {
                forgotten = true
                store.forgotten = true
                Phase.Forgotten
            }
            LinkCode.WrongPc -> Phase.WrongPc
            LinkCode.NoNetwork -> Phase.NoNetwork
            LinkCode.NoAway -> Phase.NoAway
            LinkCode.Protocol -> Phase.Mismatch
            else -> Phase.Off
        }
        val waking = wakingUntil
        if (waking != null && phase != Phase.Forgotten && clock() < waking) {
            publish(Phase.Waking)
        } else {
            wakingUntil = null
            publish(phase)
        }
    }

    private fun publish(phase: Phase) {
        _ui.update { it.copy(phase = phase, state = null) }
        if (phase != Phase.Connecting) store.saveStatus(phase)
    }

    private suspend fun drop() {
        val open = handle ?: return
        handle = null
        onIo { link.close(open) }
    }

    private suspend fun <T> onIo(block: () -> T): T = withContext(io) { block() }

    /** Run a command on the open session and take the new state from the answer. */
    suspend fun run(command: Command): Answer<PcState> = mutex.withLock {
        withContext(NonCancellable) {
            val open = handle
            val answer = if (open == null) null else onIo { Answers.state(link.run(open, command.json())) }
            if (answer !is Answer.Ok) _ui.update { it.copy(failures = it.failures + 1) }
            when (answer) {
                null -> return@withContext Answer.Error(LinkCode.Unreachable)
                is Answer.Ok -> online(answer.value)
                is Answer.Error -> when (answer.code) {
                    LinkCode.Unreachable, LinkCode.NotPaired, LinkCode.Protocol -> {
                        // The core has dropped this session already.
                        drop()
                        failed(answer.code)
                        refresh()
                    }
                    // With two microphones on the PC one may have changed and the other not, and the
                    // no comes without a new state: "Mic muted" must not stand while one hears.
                    LinkCode.Failed, LinkCode.Unavailable ->
                        if (command is Command.SetMicMuted || command is Command.SetMicVolume) refresh()
                    else -> Unit
                }
            }
            answer
        }
    }

    /** Read the PC once, on the open session. */
    suspend fun stats(): Answer<PcStats> = mutex.withLock {
        withContext(NonCancellable) {
            val open = handle ?: return@withContext Answer.Error(LinkCode.Unreachable)
            val answer = onIo { Answers.stats(link.stats(open)) }
            if (answer is Answer.Error && answer.code in LOST) {
                drop()
                failed(answer.code)
                refresh()
            }
            answer
        }
    }

    /** [run] without waiting; failures go to [problems]. */
    fun send(command: Command) {
        scope.launch {
            val answer = run(command)
            if (answer is Answer.Error) _problems.tryEmit(answer.code)
        }
    }

    /**
     * As [send], without a word when the PC says no: a mixer row can name an app that
     * has just closed, and the next list says so by itself.
     */
    fun sendQuietly(command: Command) {
        scope.launch { run(command) }
    }

    private var helping: Deferred<Boolean>? = null

    /**
     * Ask the other computer to wake the PC. It is asked once: whoever comes while the
     * question is out gets the same answer.
     */
    @Synchronized
    private fun askHelper(within: Long): Deferred<Boolean> =
        helping?.takeIf { it.isActive } ?: scope.async(io) { helper.wake(within) }.also { helping = it }

    /**
     * Send the magic packet, or away from home ask the other computer to, then look for
     * the PC every 2 s for up to 90 s. If it stays silent after the packet, the other
     * computer is asked after all, see [askLater].
     */
    fun wake() {
        // Only the last press counts, so that two never lead to two questions.
        later?.cancel()
        scope.launch {
            val record = store.record() ?: return@launch
            if (!localNetworkAllowed() || !network.online()) {
                refresh()
                return@launch
            }
            val sent = onIo { Answers.done(link.wake(record)) }
            val known = onIo { helper.known() }
            if (sent is Answer.Error) {
                if (!known) {
                    _problems.tryEmit(sent.code)
                    return@launch
                }
                if (_ui.getAndUpdate { it.copy(askingHelper = true) }.askingHelper) return@launch
            }
            try {
                if (sent is Answer.Error && !askHelper(HELPER_MS).await()) {
                    _problems.tryEmit(LinkCode.NoHelper)
                    return@launch
                }
                mutex.withLock {
                    // The other computer takes its time: the PC may have been removed meanwhile.
                    if (handle == null && !forgotten && store.record() != null) {
                        val until = clock() + WAKE_FOR_MS
                        wakingUntil = until
                        publish(Phase.Waking)
                        later?.cancel()
                        if (sent is Answer.Ok && known) later = scope.launch { askLater(until) }
                    }
                }
                refresh()
            } finally {
                if (sent is Answer.Error) _ui.update { it.copy(askingHelper = false) }
            }
        }
    }

    /** Waits to ask the other computer after a packet that may not have reached the PC. */
    @Volatile private var later: Job? = null

    /**
     * Another Wi-Fi can have the same numbers as the one at home, and then the packet went
     * out there. So when the PC is still silent a little later, the other computer is asked
     * once. Nothing is said if it does not answer: at home, Tailscale may simply be off.
     * [until] tells whether it is still the same waking.
     */
    private suspend fun askLater(until: Long) {
        delay(HELPER_AFTER_MS)
        fun waiting() = handle == null && wakingUntil == until
        val asked = mutex.withLock {
            if (!waiting() || !localNetworkAllowed() || !network.online()) return
            askHelper(HELPER_MS)
        }
        if (!asked.await()) return
        mutex.withLock { if (waiting()) wakingUntil = clock() + WAKE_FOR_MS }
    }

    /**
     * Pair with the PC whose code was scanned. This waits for a person to press Allow on
     * the PC, up to about 70 s, so the lock is not held meanwhile. `null`: it was
     * cancelled, and whatever the PC answered is not kept.
     */
    suspend fun pair(qr: String, phoneName: String): Answer<Unit>? = withContext(NonCancellable) {
        if (!localNetworkAllowed() || !network.online()) return@withContext Answer.Error(LinkCode.Unreachable)
        val attempt = ++pairing
        val identity = try {
            mutex.withLock {
                onIo { store.identity() ?: link.newIdentity().also { if (it.isNotEmpty()) store.saveIdentity(it) } }
            }
        } catch (e: IOException) {
            return@withContext Answer.Error(LinkCode.Failed)
        }
        if (identity.isEmpty()) return@withContext Answer.Error(LinkCode.Protocol)
        val answer = onIo { Answers.record(link.pair(identity, qr, phoneName)) }
        mutex.withLock {
            when {
                attempt != pairing -> null
                answer is Answer.Error -> answer
                else -> {
                    val record = (answer as Answer.Ok).value
                    drop()
                    forgotten = false
                    wakingUntil = null
                    used = OutputUse()
                    try {
                        store.savePaired(record)
                    } catch (e: IOException) {
                        return@withLock Answer.Error(LinkCode.Failed)
                    }
                    _ui.value = LinkUi(phase = Phase.Connecting, pcName = Answers.pcName(record).orEmpty())
                    refresh()
                    Answer.Ok(Unit)
                }
            }
        }
    }

    /** Stop waiting for a pairing: its answer will be thrown away. */
    fun cancelPairing() {
        pairing++
    }

    /** "Remove this PC": forget the PC and this phone's key. */
    suspend fun forget() = mutex.withLock {
        withContext(NonCancellable) {
            cancelPairing()
            drop()
            forgotten = false
            wakingUntil = null
            used = OutputUse()
            store.clear()
            _ui.value = LinkUi()
        }
    }

    /**
     * One short piece of work for the widget: connect, let [pick] choose a command from
     * the current state, run it, close. `null` from [pick] means the PC cannot do it.
     */
    suspend fun once(pick: (PcState) -> Command?): OnceResult = mutex.withLock {
        withContext(NonCancellable) {
            val record = store.record()
            val identity = onIo { store.identity() }
            when {
                record == null || identity == null -> OnceResult.NotPaired
                forgotten -> OnceResult.Forgotten
                !localNetworkAllowed() -> OnceResult.NoPermission
                !network.online() -> OnceResult.NoNetwork
                else -> {
                    val borrowed = handle
                    val opened = if (borrowed == null) onIo { Answers.open(link.open(identity, record)) } else null
                    when {
                        opened is Answer.Error -> onceFailed(opened.code)
                        else -> {
                            if (opened is Answer.Ok) remember(opened.value.record)
                            val session = borrowed ?: (opened as Answer.Ok).value.handle
                            try {
                                runOnce(session, pick)
                            } finally {
                                if (borrowed == null) onIo { link.close(session) }
                            }
                        }
                    }
                }
            }
        }
    }

    private suspend fun runOnce(session: Long, pick: (PcState) -> Command?): OnceResult {
        val before = onIo { Answers.state(link.state(session)) }
        if (before is Answer.Error) return onceFailed(before.code)
        val command = pick((before as Answer.Ok).value) ?: run {
            online(before.value)
            return OnceResult.CannotDo
        }
        return when (val after = onIo { Answers.state(link.run(session, command.json())) }) {
            is Answer.Error -> onceFailed(after.code)
            is Answer.Ok -> {
                online(after.value)
                if (command == Command.Sleep || command == Command.Restart || command == Command.ShutDown) {
                    store.saveStatus(Phase.Off)
                }
                OnceResult.Done
            }
        }
    }

    private fun onceFailed(code: LinkCode): OnceResult = when (code) {
        LinkCode.Invalid, LinkCode.Unavailable, LinkCode.Failed -> OnceResult.CannotDo
        LinkCode.NotPaired -> {
            failed(code)
            OnceResult.Forgotten
        }
        else -> {
            failed(code)
            when (code) {
                LinkCode.NoNetwork -> OnceResult.NoNetwork
                LinkCode.NoAway -> OnceResult.NoAway
                else -> OnceResult.Unreachable
            }
        }
    }

    /**
     * The widget's Wake: only the magic packet or the question to the other computer, no
     * connection to the PC. It is over in time for a broadcast.
     */
    suspend fun wakeOnce(): OnceResult {
        val start = clock()
        val record = store.record() ?: return OnceResult.NotPaired
        if (!localNetworkAllowed()) return OnceResult.NoPermission
        if (!network.online()) return OnceResult.NoNetwork
        val sent = onIo { Answers.done(link.wake(record)) }
        if (sent is Answer.Error) {
            if (!onIo { helper.known() }) {
                return if (sent.code == LinkCode.NotHome) OnceResult.NotHome else OnceResult.Unreachable
            }
            val left = ONCE_HELPER_MS - (clock() - start)
            if (left <= 0 || withTimeoutOrNull(left) { askHelper(left).await() } != true) return OnceResult.NoHelper
        }
        store.saveStatus(Phase.Waking)
        return OnceResult.Done
    }

    companion object {
        const val POLL_MS = 3_000L
        /** Between tries while the PC is not reached. A network change or a new look starts over. */
        val RETRY_STEPS_MS = longArrayOf(3_000, 5_000, 10_000, 20_000, 30_000, 60_000)
        const val WAKE_RETRY_MS = 2_000L
        const val WAKE_FOR_MS = 90_000L
        /** For the other computer: to connect, and for its answer. */
        const val HELPER_MS = WakeHelper.CONNECT_MS + WakeHelper.ANSWER_MS
        /** How long the PC may stay silent after the packet before the other computer is asked. */
        const val HELPER_AFTER_MS = 8_000L
        /** For the other computer, from the widget, whose tap has to be over in 8 s. */
        const val ONCE_HELPER_MS = 7_000L
        /** After these the core has dropped the session. */
        private val LOST = setOf(LinkCode.Unreachable, LinkCode.NotPaired, LinkCode.Protocol)
    }
}
