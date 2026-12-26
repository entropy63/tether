package app.tether.phone.apps

import android.graphics.BitmapFactory
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import app.tether.phone.data.PcStore
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.Command
import app.tether.phone.link.Link
import app.tether.phone.link.LinkCode
import app.tether.phone.link.Network
import app.tether.phone.link.PcApp
import app.tether.phone.link.PcApps
import app.tether.phone.link.isIcon
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonPrimitive

/** The connection the PC's apps are asked for and opened on. Every call blocks. */
interface AppsPort {
    fun open(): Answer<Long>

    /** `null` when it is still the list [seen]. */
    fun list(handle: Long, seen: Long): Answer<PcApps?>

    /** As many as the PC sent; see [Answers.appIcons]. */
    fun icons(handle: Long, ids: List<String>): Answer<Map<String, ByteArray?>>

    fun openApp(handle: Long, id: String): Answer<Unit>

    /** Shut the connection, even under one of the calls above. */
    fun cut(handle: Long)
}

class LinkAppsPort(
    private val link: Link,
    private val store: PcStore,
    private val network: Network,
    private val localNetworkAllowed: () -> Boolean,
) : AppsPort {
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

    override fun list(handle: Long, seen: Long) = Answers.apps(link.apps(handle, seen))

    override fun icons(handle: Long, ids: List<String>) =
        Answers.appIcons(link.appIcons(handle, JsonArray(ids.map(::JsonPrimitive)).toString()), ids)

    /** The PC's state comes with the answer. Home asks for that itself. */
    override fun openApp(handle: Long, id: String) = Answers.done(link.run(handle, Command.OpenApp(id).json()))

    override fun cut(handle: Long) = link.cut(handle)
}

/** The picture of the app with this [stamp]. */
class AppIcon(val stamp: Long, val picture: ImageBitmap)

/** What came of a tap. */
sealed interface Said {
    data class Opening(val name: String) : Said
    data object Locked : Said
    data class Gone(val name: String) : Said
    /** Windows would not open it. */
    data class Refused(val name: String) : Said
    data object NoAnswer : Said
}

/** Each one is new, even with the same words. */
class Saying(val words: Said)

data class AppsUi(
    /** `null` until there is a list, from the phone or the PC. */
    val apps: List<PcApp>? = null,
    /** In the order they were pinned, also of apps the PC no longer has. */
    val pins: List<String> = emptyList(),
    /** By the app's id. One with another stamp than the app's stays until the new one is here. */
    val icons: Map<String, AppIcon> = emptyMap(),
    /** The phone has looked for the list it kept. */
    val looked: Boolean = false,
    /** The PC did not answer when asked for its list; it is asked again. */
    val lost: Boolean = false,
    val said: Saying? = null,
)

/**
 * The PC's apps for the page that shows them. Only from [start] to [stop] does it ask the PC,
 * on a connection of its own, so that Home's own calls never wait for an icon or for an app
 * that is slow to open: the list once, then icons as [want] names them, and between two
 * questions what was tapped. To be used from one thread, the main one.
 */
class AppsFeed(
    private val port: AppsPort,
    private val shelf: AppShelf,
    /** Outlives the page: a tap and a pin count also when it closes right after. */
    private val scope: CoroutineScope,
    private val io: CoroutineDispatcher,
    private val clock: () -> Long,
    private val decode: (ByteArray) -> ImageBitmap? = ::decodeIcon,
) {
    private val _ui = MutableStateFlow(AppsUi())
    val ui: StateFlow<AppsUi> = _ui.asStateFlow()

    private var job: Job? = null
    private var line: Line? = null
    private var pc: String? = null
    private var rev = 0L
    /** The list is to be asked for. */
    private var stale = false
    private var wanted = emptyList<String>()
    /** Something new to look for on the phone, and to ask the PC for. */
    private val look = Channel<Unit>(Channel.CONFLATED)
    private val wake = Channel<Unit>(Channel.CONFLATED)
    /** Not kept on the phone, by app and stamp. */
    private val notKept = mutableSetOf<PcApp>()
    /** The PC has no picture of them that could be shown. */
    private val without = mutableSetOf<PcApp>()
    private val tries = mutableMapOf<PcApp, Int>()
    private var tapped: Long? = null
    /** When a new list moved the apps that were shown. */
    private var moved: Long? = null
    private var silence: Job? = null
    private val saving = Mutex()

    /** [online]: the PC can be asked. Otherwise only what the phone has is shown. */
    fun start(online: Boolean) {
        if (job != null) return
        val line = if (online) Line(port, io, clock).also { line = it } else null
        job = scope.launch {
            val pc = pc ?: withContext(io) { shelf.pc() } ?: return@launch
            this@AppsFeed.pc = pc
            if (!_ui.value.looked) {
                val (list, pins) = withContext(io) { shelf.list(pc) to shelf.pins(pc) }
                rev = list?.rev ?: 0
                _ui.update { it.copy(apps = list?.apps, pins = pins, looked = true) }
            }
            launch { lookOnPhone(pc) }
            if (line != null) askPc(pc, line)
        }
    }

    fun stop() {
        job?.cancel()
        job = null
        // What was said goes by itself: it may be why the PC is no longer reached.
        _ui.update { it.copy(lost = false) }
        val old = line ?: return
        line = null
        // What was tapped is still sent, on this connection or not at all.
        val opening = old.opening?.takeIf { it.isActive && old.isOpen }
        if (opening == null) old.close()
        scope.launch {
            if (opening != null) withTimeoutOrNull(LEAVE_MS) { opening.join() }
            withContext(io) { old.end() }
        }
    }

    /** The apps whose icons are on the screen or soon will be, the most urgent first. */
    fun want(ids: List<String>) {
        if (ids == wanted) return
        wanted = ids
        look.trySend(Unit)
        wake.trySend(Unit)
    }

    /** Ask for the list again. */
    fun refresh() {
        stale = true
        wake.trySend(Unit)
    }

    fun pin(id: String, on: Boolean) {
        val pc = pc ?: return
        _ui.update { it.copy(pins = if (!on) it.pins - id else if (id in it.pins) it.pins else it.pins + id) }
        scope.launch {
            saving.withLock { withContext(io) { shelf.savePins(pc, _ui.value.pins) } }
        }
    }

    /** [named]: the person was shown which one, and did not only tap a place in the grid. */
    fun open(app: PcApp, named: Boolean = false) {
        val now = clock()
        // The finger was on its way to what was there before.
        if (!named) moved?.let { if (now - it < SETTLE_MS) return }
        tapped?.let { if (now - it < AGAIN_MS) return }
        tapped = now
        val line = line ?: return say(Said.NoAnswer)
        val before = line.lost
        say(Said.Opening(app.name))
        line.opening = scope.launch {
            val answer = line.askOnce(before) { port.openApp(it, app.id) }
            if (answer !is Answer.Error || job == null) return@launch
            say(
                when (answer.code) {
                    LinkCode.Unavailable -> Said.Locked
                    LinkCode.Invalid -> Said.Gone(app.name)
                    LinkCode.Failed -> Said.Refused(app.name)
                    else -> Said.NoAnswer
                },
            )
            if (answer.code == LinkCode.Invalid) refresh()
        }
    }

    private fun say(words: Said) {
        val saying = Saying(words)
        _ui.update { it.copy(said = saying) }
        silence?.cancel()
        silence = scope.launch {
            delay(if (words is Said.Opening) 2_500 else 4_000)
            // An app that is slow to open is still being opened.
            if (words is Said.Opening) line?.opening?.join()
            _ui.update { if (it.said === saying) it.copy(said = null) else it }
        }
    }

    /** Wanted icons that are not shown yet. */
    private fun due(which: (PcApp) -> Boolean): List<PcApp> {
        val ui = _ui.value
        val apps = ui.apps.orEmpty().associateBy { it.id }
        return wanted.asSequence().mapNotNull(apps::get).distinct()
            .filter { ui.icons[it.id]?.stamp != it.stamp && which(it) }
            .take(PcApps.ICONS_AT_ONCE).toList()
    }

    private suspend fun lookOnPhone(pc: String) {
        while (true) {
            val apps = due { it !in notKept }
            if (apps.isEmpty()) {
                look.receive()
                continue
            }
            val found = withContext(io) { apps.associateWith { app -> shelf.icon(pc, app)?.let(decode) } }
            notKept += apps.filter { found[it] == null }
            show(found)
            wake.trySend(Unit)
        }
    }

    private suspend fun askPc(pc: String, line: Line) {
        stale = true
        tries.clear()
        var failures = 0
        while (true) {
            val list = stale
            val icons = if (list) emptyList() else due { it in notKept && it !in without && (tries[it] ?: 0) < TRIES }
            if (!list && icons.isEmpty()) {
                wake.receive()
                continue
            }
            val used = line.isOpen
            stale = false
            val done = if (list) askList(pc, line) else askIcons(pc, line, icons)
            if (done) {
                failures = 0
                _ui.update { it.copy(lost = false) }
                continue
            }
            stale = stale || list
            // The PC ends a connection that was silent for a while. A new one, then, at once.
            if (used) continue
            icons.forEach { tries.merge(it, 1, Int::plus) }
            if (list) _ui.update { it.copy(lost = true) }
            delay(PAUSES[failures.coerceAtMost(PAUSES.lastIndex)])
            failures++
        }
    }

    private suspend fun askList(pc: String, line: Line): Boolean {
        val answer = line.ask { port.list(it, rev) }
        if (answer !is Answer.Ok) return false
        val list = answer.value ?: return true
        rev = list.rev
        val shown = _ui.value.apps.orEmpty()
        _ui.update { it.copy(apps = list.apps) }
        if (shown.isNotEmpty() && shown.map { it.id } != list.apps.map { it.id }) moved = clock()
        // An icon may have another stamp now.
        look.trySend(Unit)
        withContext(io) { shelf.saveList(pc, list) }
        return true
    }

    private suspend fun askIcons(pc: String, line: Line, apps: List<PcApp>): Boolean {
        val byId = apps.associateBy { it.id }
        val answer = line.ask { port.icons(it, byId.keys.toList()) }
        if (answer !is Answer.Ok) return false
        val pictures = withContext(io) {
            val come = answer.value.mapKeys { byId.getValue(it.key) }
            val decoded = come.mapValues { (_, png) -> png?.let(decode) }
            shelf.saveIcons(pc, buildMap { come.forEach { (app, png) -> if (png != null && decoded[app] != null) put(app, png) } })
            decoded
        }
        without += pictures.filterValues { it == null }.keys
        // Once it has scrolled far away the phone is looked at first.
        notKept -= pictures.keys - without
        show(pictures)
        return true
    }

    private fun show(pictures: Map<PcApp, ImageBitmap?>) {
        val new = pictures.mapNotNull { (app, picture) -> picture?.let { app.id to AppIcon(app.stamp, it) } }
        if (new.isEmpty()) return
        _ui.update { ui ->
            val icons = LinkedHashMap(ui.icons)
            // The newest last.
            new.forEach { (id, icon) ->
                icons.remove(id)
                icons[id] = icon
            }
            if (icons.size > MOST_SHOWN) {
                val keep = wanted.toSet()
                val extra = icons.keys.filter { it !in keep }.take(icons.size - MOST_SHOWN)
                icons.keys.removeAll(extra.toSet())
            }
            ui.copy(icons = icons)
        }
    }

    /** The one connection of a [start], opened with its first question. One question at a time, in their order. */
    private class Line(private val port: AppsPort, private val io: CoroutineDispatcher, private val clock: () -> Long) {
        private val turn = Mutex()
        private var held: Long? = null
        private var ended = false
        /** When the PC last answered. */
        private var heard = 0L
        val isOpen @Synchronized get() = held != null

        /** How often a connection was lost or could not be made. */
        @Volatile var lost = 0
            private set

        /** The last app that was tapped, until the PC has answered. */
        var opening: Job? = null

        /** After an answer that is none the next question makes a new connection. */
        suspend fun <T> ask(question: (Long) -> Answer<T>): Answer<T> =
            turn.withLock { withContext(io) { put(question) } }

        /**
         * For what must not be done late or twice: not put at all once a connection was lost
         * since there were [before] of them, and never again. A no of the PC leaves the connection as it is.
         */
        suspend fun <T> askOnce(before: Int, question: (Long) -> Answer<T>): Answer<T> = turn.withLock {
            withContext(io) {
                if (lost != before) return@withContext Answer.Error(LinkCode.Unreachable)
                put(question, NOES)
            }
        }

        private fun <T> put(question: (Long) -> Answer<T>, noes: Set<LinkCode> = emptySet()): Answer<T> {
            // The PC may have ended it by now, and that would show only after the question. This is no loss.
            if (clock() - heard > SILENT_MS) hangUp()
            val answer = try {
                when (val handle = handle()) {
                    is Answer.Error -> handle
                    is Answer.Ok -> question(handle.value)
                }
            } catch (e: RuntimeException) {
                // Never crash the app over one question.
                Answer.Error(LinkCode.Protocol)
            }
            if (answer is Answer.Error && answer.code !in noes) {
                synchronized(this) { lost++ }
                hangUp()
            } else {
                heard = clock()
            }
            return answer
        }

        private fun handle(): Answer<Long> {
            synchronized(this) {
                if (ended) return Answer.Error(LinkCode.Unreachable)
                held?.let { return Answer.Ok(it) }
            }
            val opened = port.open()
            if (opened is Answer.Ok) {
                val late = synchronized(this) {
                    if (!ended) held = opened.value
                    ended
                }
                if (late) {
                    port.cut(opened.value)
                    return Answer.Error(LinkCode.Unreachable)
                }
            }
            return opened
        }

        private fun hangUp() {
            val handle = synchronized(this) { held.also { held = null } }
            if (handle != null) port.cut(handle)
        }

        /** No more questions. */
        @Synchronized
        fun close() {
            ended = true
        }

        /** For good, also under a question. */
        fun end() {
            close()
            hangUp()
        }
    }

    private companion object {
        /** How long a page that was closed waits for the app that was tapped just before. */
        const val LEAVE_MS = 8_000L
        /** The PC ends a connection after 90 s without a question. */
        const val SILENT_MS = 60_000L
        /** To opening an app: the PC is locked, has no such app, or Windows would not. */
        val NOES = setOf(LinkCode.Unavailable, LinkCode.Invalid, LinkCode.Failed)
        /** A second tap within this does nothing. */
        const val AGAIN_MS = 1_000L
        /** For so long after the apps moved a tap may have been meant for another. */
        const val SETTLE_MS = 500L
        val PAUSES = longArrayOf(1_000, 2_000, 5_000, 10_000, 30_000)
        /** One icon the PC chokes on must not hold up the others for ever. */
        const val TRIES = 3
        /** Of 36 KB each. */
        const val MOST_SHOWN = 150
    }
}

/** Android would show the first half of a picture that was cut off, and nothing for the rest. */
internal fun decodeIcon(png: ByteArray): ImageBitmap? {
    if (!isIcon(png)) return null
    return BitmapFactory.decodeByteArray(png, 0, png.size)?.run {
        // Hand it to the graphics side here and not in the middle of a scroll.
        prepareToDraw()
        asImageBitmap()
    }
}
