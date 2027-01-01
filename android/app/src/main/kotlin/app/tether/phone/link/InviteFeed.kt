package app.tether.phone.link

import app.tether.phone.data.PcStore
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** What the PC says of a code for another device. */
sealed interface Invite {
    /** The code is a secret: it is shown and never written or logged. */
    class Shown(val code: String, val secs: Long) : Invite {
        override fun toString() = "Shown"
    }

    data class Open(val secs: Long) : Invite

    /** A device has scanned it. [becomes] is the name it gets where [name] is taken. */
    data class Asks(val id: Long, val name: String, val becomes: String?, val secs: Long) : Invite

    data class Added(val name: String) : Invite

    data class Over(val why: InviteStop) : Invite
}

/** Why there is no code, or nothing came of it. */
enum class InviteStop(val wire: String? = null) {
    // No code.
    Busy("busy"),
    Full("full"),
    Away("away"),
    TooOften("too_often"),
    Unavailable("unavailable"),

    // The code is over.
    Expired("expired"),
    Declined("declined"),
    NoAnswer("no_answer"),
    Left("left"),
    Replaced("replaced"),
    Failed("failed"),

    /** The PC was not reached, or the connection broke: the PC ends the code then. */
    Unreachable,
    Lost,

    /** Lost after the yes: only the PC knows. */
    Unsure,

    /** The person left the page. */
    Closed,
    NotPaired,
    ;

    companion object {
        /** A newer PC may have reasons of its own. */
        fun of(wire: String?): InviteStop = entries.firstOrNull { it.wire != null && it.wire == wire } ?: Failed
    }
}

/** The connection a code belongs to. Every call blocks. */
interface InvitePort {
    fun open(): Answer<Long>
    fun invite(handle: Long): Answer<Invite>
    fun wait(handle: Long, secs: Int): Answer<Invite>
    fun answer(handle: Long, id: Long, allow: Boolean): Answer<Invite>

    /** Shut the connection, even under a [wait]. */
    fun cut(handle: Long)
}

class LinkInvitePort(
    private val link: Link,
    private val store: PcStore,
    private val network: Network,
    private val localNetworkAllowed: () -> Boolean,
) : InvitePort {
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

    override fun invite(handle: Long) = Answers.invite(link.invite(handle))
    override fun wait(handle: Long, secs: Int) = Answers.invite(link.inviteWait(handle, secs))
    override fun answer(handle: Long, id: Long, allow: Boolean) =
        Answers.invite(link.inviteAnswer(handle, id, allow))
    override fun cut(handle: Long) = link.cut(handle)
}

/** What the page shows. Times are of [InviteFeed]'s clock. */
sealed interface InviteUi {
    data object Asking : InviteUi

    class Code(val code: String, val until: Long) : InviteUi {
        override fun toString() = "Code"
    }

    data class Question(
        val id: Long,
        val name: String,
        val becomes: String?,
        val until: Long,
        /** Yes or no is on its way to the PC. */
        val answered: Boolean = false,
    ) : InviteUi

    data class Added(val name: String) : InviteUi

    data class Over(val why: InviteStop) : InviteUi
}

/**
 * One code for another device, from [start] until it is used, over or [stop]ped. The PC ends
 * it with this connection, so nothing is tried again: a new code needs a new feed, and the
 * person's fingerprint before it.
 */
class InviteFeed(
    private val port: InvitePort,
    private val clock: () -> Long,
    /** How often a question is looked at again while the person thinks. */
    private val lookMs: Long = 1_000,
) {
    private val _ui = MutableStateFlow<InviteUi>(InviteUi.Asking)
    val ui: StateFlow<InviteUi> = _ui.asStateFlow()

    private var started = false
    private var stopped = false
    private var held: Long? = null
    private var reply: Boolean? = null
    private val wake = Semaphore(0)

    @Synchronized
    fun start() {
        if (started || stopped) return
        started = true
        thread(name = "tether-invite", isDaemon = true) { work() }
    }

    /** For good. What was not decided is a no: the PC hears it from the connection's end. */
    fun stop() {
        val on = synchronized(this) {
            stopped = true
            finish(if (reply == true) InviteStop.Unsure else InviteStop.Closed)
            held
        }
        wake.release()
        on?.let { runCatching { port.cut(it) } }
    }

    /** The person's answer to the question that is on the screen. The first one counts. */
    @Synchronized
    fun answer(id: Long, allow: Boolean) {
        val question = _ui.value as? InviteUi.Question ?: return
        if (question.id != id || question.answered) return
        reply = allow
        _ui.value = question.copy(answered = true)
        wake.release()
    }

    /** The end, unless there was one. The code goes with it. */
    @Synchronized
    private fun finish(why: InviteStop) {
        if (!ended()) _ui.value = InviteUi.Over(why)
    }

    private fun ended() = _ui.value is InviteUi.Added || _ui.value is InviteUi.Over

    /** Takes in what the PC said. */
    @Synchronized
    private fun take(answer: Answer<Invite>) {
        if (ended()) return
        val said = when (answer) {
            is Answer.Ok -> answer.value
            is Answer.Error -> return finish(
                when {
                    answer.code == LinkCode.NotPaired -> InviteStop.NotPaired
                    reply == true -> InviteStop.Unsure
                    else -> InviteStop.Lost
                },
            )
        }
        val shown = _ui.value
        when (said) {
            is Invite.Shown -> _ui.value = InviteUi.Code(said.code, clock() + said.secs * 1_000)
            is Invite.Open -> Unit
            is Invite.Asks -> if (shown !is InviteUi.Question || shown.id != said.id) {
                reply = null
                _ui.value = InviteUi.Question(said.id, said.name, said.becomes, clock() + said.secs * 1_000)
            }
            is Invite.Added -> _ui.value = InviteUi.Added(said.name)
            is Invite.Over -> finish(said.why)
        }
    }

    private fun work() {
        try {
            val on = when (val opened = port.open()) {
                is Answer.Ok -> opened.value
                is Answer.Error -> return finish(
                    if (opened.code == LinkCode.NotPaired) InviteStop.NotPaired else InviteStop.Unreachable,
                )
            }
            // From here [stop] cuts it; before that it is seen below.
            synchronized(this) { held = on }
            if (synchronized(this) { ended() }) return
            take(port.invite(on))
            while (true) {
                val question = synchronized(this) { if (ended()) return else _ui.value as? InviteUi.Question }
                if (question == null) {
                    take(port.wait(on, WAIT_SECONDS))
                    continue
                }
                wake.tryAcquire(lookMs, TimeUnit.MILLISECONDS)
                val allow = synchronized(this) { if (ended()) return else reply }
                take(if (allow == null) port.wait(on, 0) else port.answer(on, question.id, allow))
            }
        } catch (e: Exception) {
            // Never crash the app over a code.
            finish(InviteStop.Lost)
        } finally {
            synchronized(this) { held }?.let { runCatching { port.cut(it) } }
        }
    }

    private companion object {
        /** The most the PC allows. */
        const val WAIT_SECONDS = 10
    }
}
