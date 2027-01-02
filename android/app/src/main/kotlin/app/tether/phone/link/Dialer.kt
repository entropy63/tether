package app.tether.phone.link

import app.tether.phone.clip.pcAddresses
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * Picks the way to the PC for every new connection: on the home Wi-Fi straight to it,
 * else (or if that fails) through Tailscale, on whatever network there is. Every connection is made here, and
 * there is one of these for each PC. All of them share one [NetworkGate], since which network
 * sockets are made on is a setting of the whole process. A connection that is open stays on the
 * network it was made on.
 */
class Dialer(
    private val link: Link,
    private val network: Network,
    /** The away address entered by hand in Settings, or empty. */
    private val typed: () -> String = { "" },
    /** The app is on screen: then any Wi-Fi may be the home one. */
    private val inFront: () -> Boolean = { true },
    private val gate: NetworkGate = NetworkGate(network),
) : Link by link {
    /**
     * As [Link.open]. With no way to try at all it says so, without sending anything:
     * `no_network`, or `no_away` when only an away address could help and none is known.
     */
    override fun open(identity: ByteArray, record: String): String {
        if (!network.online()) return refused(LinkCode.NoNetwork)
        val hand = typed().trim()
        val away = hand.isNotEmpty() || awayAddresses(record).isNotEmpty()
        var wifi = false
        var near = false
        var answer: String? = null
        fun home() = gate.on(wifi = true) { found ->
            if (found) link.dial(identity, record, home = true, away = false, typed = "") else null
        }
        // Home first, on the Wi-Fi the PC was last seen on.
        gate.on(wifi = true) { found ->
            wifi = found
            near = found && nearHome(record)
            if (near) answer = link.dial(identity, record, home = true, away = false, typed = "")
        }
        answer?.let { if (settled(it)) return it }
        if (away) {
            // With a VPN on, Android may not let a socket be tied to the Wi-Fi under it,
            // so the home addresses get a second try the normal way.
            val again = near && network.vpn()
            answer = gate.on(wifi = false) { link.dial(identity, record, home = again, away = true, typed = hand) }
            answer?.let { if (settled(it)) return it }
        }
        // Another Wi-Fi, but someone is looking: the home network may have changed its
        // numbers. With Tether closed nothing there is asked.
        if (wifi && !near && inFront()) {
            val there = home()
            if (there != null && (answer == null || settled(there))) return there
        }
        return answer ?: refused(LinkCode.NoAway)
    }

    /** The home network or nothing: a camera is not sent over Tailscale or mobile data, nor to another Wi-Fi. */
    override fun openHome(identity: ByteArray, record: String): String {
        if (!nearHome(record)) return refused(LinkCode.NotHome)
        return gate.on(wifi = true) { wifi ->
            if (wifi) link.dial(identity, record, home = true, away = false, typed = "") else refused(LinkCode.NotHome)
        }
    }

    /** Pairing is for the home network only. */
    override fun pair(identity: ByteArray, qr: String, phoneName: String): String =
        gate.on(wifi = true) { wifi ->
            if (wifi) link.pair(identity, qr, phoneName) else refused(LinkCode.Unreachable)
        }

    /** The wake packet cannot leave the home network, so elsewhere it says so. */
    override fun wake(record: String): String {
        // Seen without waiting for the calls that are under way on another network.
        if (!nearHome(record)) return refused(LinkCode.NotHome)
        return gate.on(wifi = true) { wifi ->
            if (wifi) link.wake(record) else refused(LinkCode.NotHome)
        }
    }

    private fun nearHome(record: String): Boolean {
        val addresses = pcAddresses(record)
        return addresses.isEmpty() || network.near(addresses)
    }

    /** Nothing further to try: it worked, or the PC itself answered. */
    private fun settled(answer: String) = when (val read = Answers.open(answer)) {
        is Answer.Ok -> true
        is Answer.Error -> read.code == LinkCode.NotPaired || read.code == LinkCode.Protocol
    }

    private fun refused(code: LinkCode) = """{"error":"${code.wire}"}"""
}

/** The away addresses the PC has named, as stored in its record. */
fun awayAddresses(record: String): List<String> = runCatching {
    Json.parseToJsonElement(record).jsonObject["away"]?.jsonArray.orEmpty().map { it.jsonPrimitive.content }
}.getOrDefault(emptyList())

/**
 * What may be entered by hand: an address Tailscale gives out (100.64 to 100.127) or a
 * host name. The core holds a name to the same range once it is looked up.
 */
fun isAwayAddress(text: String): Boolean {
    val parts = text.split('.')
    if (parts.size == 4 && parts.all { it.toIntOrNull() != null }) {
        val numbers = parts.map { it.toInt() }
        return numbers.all { it in 0..255 } && numbers[0] == 100 && numbers[1] in 64..127 &&
            parts.all { it == it.toInt().toString() }
    }
    val labels = text.removeSuffix(".").split('.')
    return text.length <= 253 && text.any { it in 'a'..'z' || it in 'A'..'Z' } && labels.all { label ->
        label.length in 1..63 && !label.startsWith('-') && !label.endsWith('-') &&
            label.all { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' || it == '-' }
    }
}

/**
 * Calls that need sockets on the Wi-Fi run together, and so do calls that need them on
 * the default network; the two kinds wait for each other.
 */
class NetworkGate(private val network: Network) {
    private val lock = ReentrantLock()
    private val free = lock.newCondition()
    private var users = 0
    private var onWifi = false

    /** [block] is told whether there is a Wi-Fi, when [wifi] asked for it. */
    fun <T> on(wifi: Boolean, block: (Boolean) -> T): T {
        val found = lock.withLock {
            while (users > 0 && onWifi != wifi) free.awaitUninterruptibly()
            onWifi = wifi
            val found = wifi && network.useWifi()
            if (!wifi) network.useDefault()
            users++
            found
        }
        try {
            return block(found)
        } finally {
            lock.withLock {
                users--
                free.signalAll()
            }
        }
    }
}
