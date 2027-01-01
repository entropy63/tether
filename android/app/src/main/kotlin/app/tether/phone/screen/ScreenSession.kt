package app.tether.phone.screen

import app.tether.phone.link.Answer
import app.tether.phone.link.LinkCode
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The video's own connection to the PC. Every call blocks. */
interface ScreenPort {
    /** Connect and start: the handle and what the PC sends. */
    fun open(ask: String): ScreenOpened

    /** Empty once it is over. */
    fun next(handle: Long): ByteArray
    fun wantKey(handle: Long)

    /** End it, also while [next] waits. */
    fun cut(handle: Long)
}

sealed interface ScreenOpened {
    data class Ok(val handle: Long, val info: ScreenInfo) : ScreenOpened
    data class No(val why: ScreenPhase) : ScreenOpened
}

/** Where the pictures go. [key]: it stands on its own. */
interface PictureSink {
    /** Whom the pictures are for. Called from any thread. */
    interface Viewer {
        /** Someone still waits for them. */
        val watching: Boolean
        /** It starts over, from a picture that stands on its own. */
        fun needsKey()
        /** Pictures come, and it cannot show them. */
        fun cannotShow()
    }

    /** What comes next is for [viewer]. */
    fun begin(viewer: Viewer) = Unit

    /** False: it cannot start from this picture and needs a key one. */
    fun picture(data: ByteArray, offset: Int, key: Boolean): Boolean
    fun sizes(width: Int, height: Int)
}

enum class ScreenPhase {
    Connecting,
    Showing,

    /** The lock screen or an administrator question. */
    Hidden,

    /** The switch on the PC is off. */
    SwitchedOff,
    Unavailable,

    /** "Stop" was pressed on the PC. */
    Stopped,

    /** The connection or the capture failed. */
    Lost,

    /** The PC gave up before its first picture. */
    NoPicture,
    /** The PC's screen is off or covered by its own lid: nothing to show. */
    NothingToSee,

    /** Pictures came, but Android could not decode or draw them. */
    NotDrawn,
}

data class ScreenUi(
    val phase: ScreenPhase = ScreenPhase.Connecting,
    val info: ScreenInfo? = null,
    val pointer: Pair<Float, Float>? = null,
)

/**
 * One viewing of the PC's screen, from its creation until [close]. Pictures go to
 * [sink]; the rest is told by [ui].
 */
class ScreenSession(
    private val port: ScreenPort,
    private val sink: PictureSink,
    ask: String,
    scope: CoroutineScope,
    io: CoroutineDispatcher,
) {
    private val lock = Any()
    private var handle: Long? = null
    private var closed = false
    /** A key picture is on its way. */
    @Volatile private var asked = false
    private val state = MutableStateFlow(ScreenUi())
    val ui: StateFlow<ScreenUi> = state.asStateFlow()

    /** Over once the connection is gone. After a [close] while the PC has not answered yet, that is later. */
    val work: Job = scope.launch { withContext(io) { run(ask) } }

    private fun run(ask: String) {
        val opened = when (val o = port.open(ask)) {
            is ScreenOpened.No -> return state.update { it.copy(phase = o.why) }
            is ScreenOpened.Ok -> o
        }
        synchronized(lock) {
            if (closed) return port.cut(opened.handle)
            handle = opened.handle
        }
        sink.begin(viewer(opened.handle))
        sink.sizes(opened.info.width, opened.info.height)
        state.update { it.copy(info = opened.info) }
        var shown = false
        while (true) {
            val packet = ScreenPacket.parse(port.next(opened.handle))
            if (synchronized(lock) { closed }) return
            when (packet) {
                null -> return ended(ScreenPhase.Lost)
                is ScreenPacket.End -> return ended(
                    when {
                        packet.stopped -> ScreenPhase.Stopped
                        packet.blind -> ScreenPhase.NothingToSee
                        shown -> ScreenPhase.Lost
                        else -> ScreenPhase.NoPicture
                    },
                )
                is ScreenPacket.Picture -> {
                    shown = true
                    if (sink.picture(packet.data, 1, packet.key)) {
                        asked = false
                        showing()
                    } else if (!asked) {
                        asked = true
                        port.wantKey(opened.handle)
                    }
                }
                is ScreenPacket.Hidden ->
                    state.update { it.copy(phase = if (packet.hidden) ScreenPhase.Hidden else ScreenPhase.Showing) }
                is ScreenPacket.Sizes -> {
                    sink.sizes(packet.info.width, packet.info.height)
                    state.update { it.copy(info = packet.info) }
                }
                is ScreenPacket.Pointer -> state.update { it.copy(pointer = packet.at) }
                ScreenPacket.Beat -> Unit
            }
        }
    }

    // Unless the sink has said meanwhile that it cannot.
    private fun showing() = synchronized(lock) {
        if (!closed) state.update { it.copy(phase = ScreenPhase.Showing) }
    }

    private fun viewer(handle: Long) = object : PictureSink.Viewer {
        override val watching get() = synchronized(lock) { !closed }

        override fun needsKey(): Unit = synchronized(lock) {
            if (closed) return
            asked = true
            state.update { if (it.phase == ScreenPhase.Showing) it.copy(phase = ScreenPhase.Connecting) else it }
            port.wantKey(handle)
        }

        override fun cannotShow() = ended(ScreenPhase.NotDrawn)
    }

    private fun ended(why: ScreenPhase): Unit = synchronized(lock) {
        if (closed) return
        state.update { it.copy(phase = why, pointer = null) }
        close()
    }

    /** A new place to draw on needs a picture that stands on its own. */
    fun redraw() {
        synchronized(lock) { if (!closed) handle?.let(port::wantKey) }
    }

    fun close() {
        synchronized(lock) {
            if (closed) return
            closed = true
            handle?.let(port::cut)
        }
    }
}

/** What an answer that is not a video means to the person. */
fun screenRefusal(answer: Answer.Error): ScreenPhase = when (answer.code) {
    LinkCode.Unavailable -> ScreenPhase.Unavailable
    else -> ScreenPhase.Lost
}
