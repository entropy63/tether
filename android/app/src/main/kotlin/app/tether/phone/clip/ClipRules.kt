package app.tether.phone.clip

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * The rules of capture and sync, as plain functions so that they can be tested.
 * Nothing here is ever logged.
 */

/** A ClipDescription extra on everything Tether puts on the clipboard, so that capture leaves it alone. */
const val OWN_MARKER = "app.tether.phone.own"

/** `ClipDescription.EXTRA_IS_SENSITIVE`, which is a named constant only from Android 13. */
const val SENSITIVE_MARKER = "android.content.extra.IS_SENSITIVE"

private const val MB = 1024L * 1024

object CaptureLimits {
    /** The same as the protocol's limit for a text. */
    const val TEXT_BYTES = 4 * MB
    /** The picture as the other app hands it over. */
    const val IMAGE_SOURCE_BYTES = 64 * MB
    /** The protocol takes no bigger PNG. */
    const val IMAGE_PNG_BYTES = 64 * MB
    /** Bigger pictures are scaled down, so that decoding them cannot use up the memory. */
    const val IMAGE_PIXELS = 16_000_000L
    const val THUMB_SIDE = 88
    /** Files of one copy. */
    const val FILES = 100
    /** All files of one copy together. */
    const val COPY_BYTES = 1024 * MB
    /** All files kept for the history together. */
    const val STORE_BYTES = 2048 * MB
    /** Room that must stay free on the phone. */
    const val SPARE_BYTES = 256 * MB
}

private const val DENIAL = "Denying clipboard access"

/**
 * The line Android logs when it keeps a clipboard change from [packageName] because
 * the app is not in front. It is the only sign a background app gets of a copy.
 */
fun isClipboardDenial(line: String, packageName: String): Boolean {
    val at = line.indexOf(DENIAL)
    if (at < 0) return false
    fun partOfName(c: Char?) = c != null && (c.isLetterOrDigit() || c == '_')
    var from = line.indexOf(packageName, at + DENIAL.length)
    while (from >= 0) {
        val end = from + packageName.length
        val before = line.getOrNull(from - 1)
        val after = line.getOrNull(end)
        val longer = partOfName(after) || (after == '.' && partOfName(line.getOrNull(end + 1)))
        if (!partOfName(before) && before != '.' && !longer) return true
        from = line.indexOf(packageName, from + 1)
    }
    return false
}

/** `date time uid pid tid level`, as `logcat -v threadtime -v uid` writes a line. */
private val UID_LINE = Regex("""^\d\d-\d\d\s+[\d:.]+\s+(\w+):?\s+\d+\s+\d+\s+[VDIWEF]\s""")

/**
 * Whether a log holds lines of other apps or the system. Without the person's yes to
 * "access device logs", Android hands an app only its own, those of its earlier
 * processes included, so it is the app's id that counts and not the process's.
 */
fun hasForeignLogLines(lines: Sequence<String>, ownUid: Int): Boolean {
    // logcat may write the id as a number or as the user name Android gives it.
    val own = setOf(ownUid.toString(), "u${ownUid / 100_000}_a${ownUid % 100_000 - 10_000}")
    return lines.any { line -> UID_LINE.find(line)?.groupValues?.get(1)?.let { it !in own } == true }
}

private const val NAME_CHARS = 120
private const val NAME_BYTES = 200
private val RESERVED = setOf("con", "prn", "aux", "nul") + (1..9).flatMap { listOf("com$it", "lpt$it") }

private fun reorders(c: Char) = c in '\u200e'..'\u200f' || c in '\u202a'..'\u202e' || c in '\u2066'..'\u2069'

/**
 * Another app's name for a file, made safe: a plain name inside our folder that
 * Android and Windows both accept. The same rules as the shared core's.
 */
fun safeName(name: String?): String {
    val last = name.orEmpty().substringAfterLast('/').substringAfterLast('\\')
    var out = last
        .map { c -> if (c in "<>:\"|?*" || c.isISOControl() || reorders(c)) '_' else c }
        .joinToString("")
        .trim(' ', '.')
    // Cut in the middle of the name, so that the ending survives.
    val dot = out.lastIndexOf('.')
    val ending = if (dot > 0 && out.length - dot <= 16) out.substring(dot) else ""
    var stem = out.dropLast(ending.length)
    while (stem.isNotEmpty() && (stem + ending).let { it.length > NAME_CHARS || it.encodeToByteArray().size > NAME_BYTES }) {
        stem = stem.dropLast(if (stem.last().isLowSurrogate()) 2 else 1)
    }
    out = (stem + ending).trim(' ', '.')
    if (out.substringBefore('.').trimEnd().lowercase() in RESERVED) out = "_$out"
    return out.ifEmpty { "file" }
}

/** "photo.jpg", "photo (2).jpg", …: the first that [taken] does not know. */
fun freeName(name: String, taken: (String) -> Boolean): String {
    if (!taken(name)) return name
    val dot = name.lastIndexOf('.').takeIf { it > 0 } ?: name.length
    var n = 2
    while (true) {
        val next = "${name.substring(0, dot)} ($n)${name.substring(dot)}"
        if (!taken(next)) return next
        n++
    }
}

/** What the screens show when the core answers with an error code. */
fun statusFor(code: String): SyncStatus = when (code) {
    "off" -> SyncStatus.OffOnPc
    "protocol" -> SyncStatus.Mismatch
    "not_paired" -> SyncStatus.NotPaired
    "locked" -> SyncStatus.Locked
    else -> SyncStatus.Waiting
}

/** Everything that decides whether to talk to the PC at all. */
data class Conditions(
    val sync: Boolean,
    val historyOpen: Boolean,
    /** A PC is paired and has not forgotten this phone. */
    val paired: Boolean,
    val localNetwork: Boolean,
    /** There is a network. */
    val online: Boolean,
    /** The screen is on. */
    val interactive: Boolean,
)

/** `null`: connect. Otherwise the state to show while not connected. */
fun idleStatus(now: Conditions, transferring: Boolean): SyncStatus? = when {
    !now.sync -> SyncStatus.Off
    !now.historyOpen -> SyncStatus.Locked
    !now.paired -> SyncStatus.NotPaired
    !now.localNetwork -> SyncStatus.NoLocalNetwork
    !now.online -> SyncStatus.Waiting
    !now.interactive && !transferring -> SyncStatus.Waiting
    else -> null
}

/** Waiting longer after each failure in a row, up to a few minutes. */
class Backoff {
    private var failures = 0

    fun next(): Long = STEPS_MS[failures.coerceAtMost(STEPS_MS.lastIndex)].also { failures++ }

    fun reset() {
        failures = 0
    }

    companion object {
        val STEPS_MS = longArrayOf(2_000, 5_000, 15_000, 30_000, 60_000, 120_000, 180_000)
    }
}

/**
 * When to open the reader for a denial line. Lines that come close together open it
 * once now and once more shortly after, and a runaway repeat is cut off.
 */
class LaunchGate(private val gapMs: Long = 600, private val most: Int = 12, private val windowMs: Long = 10_000) {
    private val recent = ArrayDeque<Long>()
    private var pendingAt: Long? = null

    /** How long to wait before opening, or `null` when this line needs nothing. */
    @Synchronized
    fun ask(now: Long): Long? {
        pendingAt?.let { if (it > now) return null }
        while (recent.isNotEmpty() && now - recent.first() > windowMs) recent.removeFirst()
        if (recent.size >= most) return null
        val at = maxOf(now, (recent.lastOrNull() ?: (now - gapMs)) + gapMs)
        recent.addLast(at)
        pendingAt = at
        return at - now
    }
}

/** Where the PC is known to be: the addresses of the pairing and the one that last worked. */
internal fun pcAddresses(record: String): List<String> = runCatching {
    val pc = Json.parseToJsonElement(record).jsonObject
    pc["addresses"]?.jsonArray.orEmpty().map { it.jsonPrimitive.content } +
        listOfNotNull((pc["last"] as? JsonPrimitive)?.takeIf { it.isString }?.content?.substringBeforeLast(':')) +
        // Kept up to date by the PC, unlike the addresses in the pairing code.
        pc["wake"]?.jsonArray.orEmpty().mapNotNull { it.jsonObject["broadcast"]?.jsonPrimitive?.content }
}.getOrDefault(emptyList())

/**
 * A copy whose small window closed without ever having the focus, as happens when the
 * screen goes off right after. It is still on the clipboard: take it once the phone is
 * next in use, unless that is too long after to be the same one.
 */
class MissedCopy(private val keptMs: Long = 10 * 60_000L) {
    private var at: Long? = null

    fun missed(now: Long) {
        at = now
    }

    /** A window got the focus, so whatever was waiting has been read. */
    fun seen() {
        at = null
    }

    /** Whether to look again now. Says yes once at most for each miss. */
    fun due(now: Long): Boolean = at?.let { now - it <= keptMs }.also { at = null } == true
}
