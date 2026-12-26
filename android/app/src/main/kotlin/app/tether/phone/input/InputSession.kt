package app.tether.phone.input

import app.tether.phone.data.PcStore
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.Blocked
import app.tether.phone.link.Link
import app.tether.phone.link.LinkCode
import app.tether.phone.link.Network
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/** The session input goes over, apart from the one for everything else. Every call blocks. */
interface InputPort {
    fun open(): Answer<Long>
    fun send(handle: Long, events: String): Answer<Blocked?>
    fun close(handle: Long)
}

class LinkInputPort(
    private val link: Link,
    private val store: PcStore,
    private val network: Network,
    private val localNetworkAllowed: () -> Boolean,
) : InputPort {
    override fun open(): Answer<Long> {
        val record = store.record()
        val identity = store.identity()
        if (record == null || identity == null || store.forgotten) return Answer.Error(LinkCode.NotPaired)
        if (!localNetworkAllowed() || !network.online()) return Answer.Error(LinkCode.Unreachable)
        return when (val opened = Answers.open(link.open(identity, record))) {
            is Answer.Ok -> Answer.Ok(opened.value.handle)
            is Answer.Error -> opened
        }
    }

    override fun send(handle: Long, events: String) = Answers.input(link.input(handle, events))

    override fun close(handle: Long) = link.close(handle)
}

data class InputUi(
    val connected: Boolean = false,
    val blocked: Blocked? = null,
    /** The toggles that are on. */
    val mods: Map<PcModifier, Latch> = emptyMap(),
)

/**
 * Sends mouse and keyboard to the PC for as long as the screen is up, then [close].
 *
 * One message is on its way at a time; what happens meanwhile goes into the next one.
 * A message that failed is never sent again, since it may have arrived: what waited
 * behind it is dropped too, and [lost] says so. Held buttons and keys are let go on
 * [close]; when the link drops the PC lets them go by itself.
 */
class InputSession(
    private val port: InputPort,
    scope: CoroutineScope,
    private val io: CoroutineDispatcher,
    private val clock: () -> Long,
) {
    private val lock = Any()
    private val queue = InputQueue()
    /** Buttons that are down, as far as what was queued says. */
    private val held = LinkedHashSet<MouseButton>()
    private val modifiers = Modifiers(clock)
    /** Fingers that are down on the PC's touch screen, where each was last said to be. */
    private val fingers = LinkedHashMap<Int, InputEvent.Touch>()
    @Volatile private var closed = false
    private val signal = Channel<Unit>(Channel.CONFLATED)

    /** Tell the PC how long moves took. Only for a PC that knows it. */
    @Volatile var smooth = false

    /** Two fingers that spread or close. */
    val zoom: Zoom = object : Zoom {
        override fun allowed() = synchronized(lock) { !closed && modifiers.canZoom }
        override fun by(notches: Int) = change { modifiers.zoom(notches) }
        override fun done() = change { modifiers.zoomDone() }
    }

    private val _ui = MutableStateFlow(InputUi())
    val ui: StateFlow<InputUi> = _ui.asStateFlow()

    private val _lost = MutableSharedFlow<Unit>(extraBufferCapacity = 1)
    /** Something the person did has not reached the PC. */
    val lost: SharedFlow<Unit> = _lost.asSharedFlow()

    private val work = scope.launch { work() }

    /** Whether everything, the closing included, is done. */
    val finished get() = work.isCompleted

    fun send(events: List<InputEvent>) {
        synchronized(lock) {
            if (closed) return
            events.forEach { each ->
                val event = if (each is InputEvent.Move && each.over != 0 && !smooth) each.copy(over = 0) else each
                if (event is InputEvent.Button) {
                    // No second "down", and no "up" for a button that is not held.
                    val changes = if (event.down) held.add(event.button) else held.remove(event.button)
                    if (!changes) return@forEach
                }
                if (event is InputEvent.Touch) {
                    if ((event.phase == TouchPhase.Down) == (event.id in fingers)) return@forEach
                    if (event.phase == TouchPhase.Up) fingers.remove(event.id) else fingers[event.id] = event
                }
                modifiers.apply(event, held.isNotEmpty()).forEach(queue::add)
            }
            showModifiers()
        }
        signal.trySend(Unit)
    }

    /** A tap on the Ctrl, Win, Alt or Shift toggle. */
    fun tap(modifier: PcModifier) = change { modifiers.tap(modifier) }

    /** Turn every toggle off; what the fingers are doing goes on. */
    fun togglesOff() = change { modifiers.off() }

    /** The fingers left the pad or the scroll strip. */
    fun lifted() = change { modifiers.lifted(held.isNotEmpty()) }

    /** Open the Start menu. */
    fun start() = change { modifiers.start() }

    private fun change(events: () -> List<InputEvent>) {
        synchronized(lock) {
            if (closed) return
            events().forEach(queue::add)
            showModifiers()
        }
        signal.trySend(Unit)
    }

    private fun showModifiers() = _ui.update { it.copy(mods = modifiers.shown()) }

    /** The app is no longer in front. */
    fun releaseAll() {
        synchronized(lock) { release() }
        signal.trySend(Unit)
    }

    /** What still waits is dropped, held buttons are let go, and the session ends. */
    fun close() {
        synchronized(lock) {
            if (closed) return
            closed = true
            queue.clear()
            release()
        }
        signal.trySend(Unit)
    }

    private fun release() {
        fingers.values.forEach { queue.add(it.copy(phase = TouchPhase.Up)) }
        fingers.clear()
        held.forEach { queue.add(InputEvent.Button(it, false)) }
        held.clear()
        modifiers.release().forEach(queue::add)
        showModifiers()
    }

    private suspend fun work() {
        var handle: Long? = null
        var sentAt = 0L
        while (true) {
            val open = handle
            if (open == null) {
                if (closed) break
                val began = clock()
                when (val opened = withContext(io) { port.open() }) {
                    is Answer.Ok -> {
                        handle = opened.value
                        sentAt = clock()
                        _ui.update { it.copy(connected = true) }
                        // What was done a while ago would surprise if it happened now.
                        if (clock() - began > STALE_MS) drop()
                    }
                    is Answer.Error -> {
                        drop()
                        withTimeoutOrNull(RETRY_MS) { signal.receive() }
                    }
                }
                continue
            }
            var holding = false
            var ending = false
            val batch = synchronized(lock) {
                holding = held.isNotEmpty() || modifiers.holding || fingers.isNotEmpty()
                ending = closed
                queue.take()
            }
            if (batch.isEmpty()) {
                if (ending) break
                // An empty message says "still here": often while a button is held, as
                // the PC lets go after 3 s of silence, and now and then otherwise.
                val due = sentAt + (if (holding) HOLD_MS else IDLE_MS) - clock()
                if (due > 0) {
                    withTimeoutOrNull(due) { signal.receive() }
                    continue
                }
            }
            val answer = withContext(io) { port.send(open, batch.toJson()) }
            sentAt = clock()
            when (answer) {
                is Answer.Ok -> if (batch.isNotEmpty() || answer.value != null) {
                    _ui.update { it.copy(blocked = answer.value) }
                }
                is Answer.Error -> {
                    val gone = answer.code in GONE
                    synchronized(lock) {
                        val anything = batch.isNotEmpty() || !queue.isEmpty
                        queue.clear()
                        // On a live session the PC still holds them; otherwise it has let go.
                        if (gone) {
                            held.clear()
                            modifiers.forget()
                            showModifiers()
                        } else {
                            release()
                        }
                        if (anything) _lost.tryEmit(Unit)
                    }
                    if (gone) {
                        withContext(io) { port.close(open) }
                        handle = null
                        _ui.update { InputUi() }
                    }
                }
            }
        }
        handle?.let { withContext(io) { port.close(it) } }
        _ui.value = InputUi()
    }

    /** Nothing that could not be sent is kept for later. */
    private fun drop() {
        synchronized(lock) {
            val anything = !queue.isEmpty
            queue.clear()
            held.clear()
            modifiers.forget()
            showModifiers()
            if (anything) _lost.tryEmit(Unit)
        }
    }

    companion object {
        const val HOLD_MS = 1_000L
        const val IDLE_MS = 30_000L
        const val RETRY_MS = 3_000L
        const val STALE_MS = 3_000L
        private val GONE = setOf(LinkCode.Unreachable, LinkCode.NotPaired, LinkCode.Protocol)
    }
}
