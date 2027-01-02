package app.tether.phone.ui.setup

import app.tether.phone.link.Answer
import app.tether.phone.link.LinkCode
import app.tether.phone.ui.ThisDevice
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import java.util.Base64

/** Every Tether pairing code starts with this (crates/tether-link/src/pairing.rs). */
const val PAIR_PREFIX = "tether1:"

private const val MAX_CODE = 4096
private const val MAX_NAME = 40

sealed interface PairState {
    data object Scanning : PairState

    /** A code was read; the person has not yet agreed to it. The code is a secret. */
    class Confirm(val code: String, val pcName: String) : PairState {
        override fun toString() = "Confirm"
    }

    /** Sent; someone has to press Allow, on the PC or on the phone that shows the code. */
    data class Waiting(val pcName: String) : PairState

    /** Stopped. [problem] is false when it was the person's own choice. */
    data class Failed(val message: String, val problem: Boolean = true) : PairState

    data object Paired : PairState
}

/**
 * The PC's name as the code gives it, safe to show: anyone can draw such a code, so
 * control characters and direction overrides go and the length is capped. `null` if
 * the code cannot be read at all.
 */
fun pcNameInCode(code: String): String? = inCode(code, "n")?.let(::cleanName)

/** Which PC the code is of, whatever it is called: the core talks to no other. */
fun fingerprintInCode(code: String): String? = inCode(code, "f")

private fun inCode(code: String, field: String): String? = runCatching {
    require(code.length <= MAX_CODE && code.startsWith(PAIR_PREFIX))
    val json = String(Base64.getUrlDecoder().decode(code.removePrefix(PAIR_PREFIX)), Charsets.UTF_8)
    val text = (Json.parseToJsonElement(json) as JsonObject)[field] as JsonPrimitive
    require(text.isString)
    text.content
}.getOrNull()

fun cleanName(raw: String): String {
    val kept = StringBuilder()
    var length = 0
    var space = false
    var at = 0
    while (at < raw.length && length < MAX_NAME) {
        val point = raw.codePointAt(at)
        at += Character.charCount(point)
        val type = Character.getType(point).toByte()
        when {
            Character.isWhitespace(point) || Character.isSpaceChar(point) -> space = kept.isNotEmpty()
            Character.isISOControl(point) || type == Character.FORMAT || type == Character.SURROGATE ||
                type == Character.PRIVATE_USE || type == Character.UNASSIGNED -> Unit
            else -> {
                if (space) {
                    kept.append(' ')
                    length++
                    space = false
                }
                kept.appendCodePoint(point)
                length++
            }
        }
    }
    return kept.toString().ifEmpty { "this PC" }
}

/** Whether a scanned code should be put to the person. */
fun shouldOffer(code: String, state: PairState, refused: String?): Boolean =
    code.startsWith(PAIR_PREFIX) && code != refused &&
        (state == PairState.Scanning || state is PairState.Failed)

fun pairError(code: LinkCode): String = when (code) {
    LinkCode.Declined ->
        "This ${ThisDevice.word} was not allowed, or nobody pressed Allow in time. Show a new code and try again."
    LinkCode.CodeExpired -> "That code has expired. Show a new one and scan it."
    LinkCode.BadCode -> "That code did not work. Show a new one and scan it."
    LinkCode.Unreachable ->
        "Cannot reach the PC. Are the ${ThisDevice.word} and PC on the same Wi-Fi? Check that the firewall on the PC allows Tether."
    LinkCode.WrongPc -> "Another device answered, not the PC that showed this code. Check the Wi-Fi and try again."
    LinkCode.Protocol -> "Pairing failed. Update Tether on the PC and ${ThisDevice.word}, then try again."
    else -> "Pairing failed. Show a new code on the PC and try again."
}

/**
 * Scan, ask, wait, done. It outlives the screen, so a rebuilt screen still shows a
 * pairing that is under way. Use from the main thread.
 */
class PairingController(
    private val scope: CoroutineScope,
    /** `null` when cancelled. */
    private val pair: suspend (String) -> Answer<Unit>?,
    private val abandon: () -> Unit,
) {
    private val _state = MutableStateFlow<PairState>(PairState.Scanning)
    val state: StateFlow<PairState> = _state.asStateFlow()

    /** The camera still sees a code that was just turned down: do not ask again by itself. */
    private var refused: String? = null
    private var attempt = 0

    fun scanned(text: String) {
        val code = text.trim()
        if (!shouldOffer(code, _state.value, refused)) return
        val name = pcNameInCode(code)
        _state.value = if (name == null) {
            refused = code
            PairState.Failed(pairError(LinkCode.BadCode))
        } else {
            PairState.Confirm(code, name)
        }
    }

    fun confirm() {
        val asked = _state.value as? PairState.Confirm ?: return
        refused = asked.code
        _state.value = PairState.Waiting(asked.pcName)
        val mine = ++attempt
        scope.launch {
            val answer = pair(asked.code)
            if (mine != attempt) return@launch
            _state.value = when (answer) {
                null -> PairState.Scanning
                is Answer.Ok -> PairState.Paired
                is Answer.Error -> PairState.Failed(pairError(answer.code))
            }
        }
    }

    fun cancel() {
        when (val now = _state.value) {
            is PairState.Confirm -> {
                refused = now.code
                _state.value = PairState.Failed("Not paired. Nothing was changed.", problem = false)
            }
            is PairState.Waiting -> {
                attempt++
                abandon()
                _state.value = PairState.Failed(
                    "Cancelled. If the PC or the other phone still asks, answer no there.", problem = false,
                )
            }
            else -> Unit
        }
    }

    /** Start over; the same code may be scanned again. */
    fun reset() {
        cancel()
        refused = null
        _state.value = PairState.Scanning
    }
}
