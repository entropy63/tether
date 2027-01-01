package app.tether.phone.link

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import java.io.IOException
import java.net.Inet4Address
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Socket
import java.net.SocketTimeoutException
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.util.concurrent.ExecutionException
import java.util.concurrent.FutureTask
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject

/** Another computer at home that can wake the PC while the phone is elsewhere. */
interface Helper {
    /** Has the person entered one? */
    fun known(): Boolean

    /** Ask it to wake the PC, for at most [within] milliseconds. Whether it said it does. */
    fun wake(within: Long): Boolean
}

object NoHelper : Helper {
    override fun known() = false
    override fun wake(within: Long) = false
}

/** Where the helper program "Tether Wake" listens. */
data class HelperAddress(val host: String, val port: Int) {
    /** As it is kept and shown again. */
    fun text() = if (port == PORT) host else "$host:$port"

    companion object {
        /** `PORT` of the program. */
        const val PORT = 47830
    }
}

/**
 * The address the program shows, pasted whole (`http://name:port/`) or only the name or
 * address in it, with or without the port. The host is held to the rule of [isAwayAddress].
 */
fun helperAddress(text: String): HelperAddress? {
    val bare = text.trim().let { if (it.startsWith("http://", ignoreCase = true)) it.substring(7) else it }.removeSuffix("/")
    val host = bare.substringBefore(':')
    val port = if (':' in bare) {
        bare.substringAfter(':').takeIf { it.length in 1..5 && it.all { c -> c in '0'..'9' } }?.toInt()
    } else {
        HelperAddress.PORT
    }
    if (port == null || port !in 1..65535 || !isAwayAddress(host)) return null
    return HelperAddress(host, port)
}

/** Tailscale's own range, 100.64.0.0/10. */
fun isTailscale(address: InetAddress): Boolean {
    val bytes = address.address
    return address is Inet4Address && bytes[0].toInt() == 100 && bytes[1].toInt() and 0xC0 == 64
}

sealed interface HelperAnswer {
    /** The program answered, and this is the PC it wakes. */
    data class Wakes(val pc: String) : HelperAnswer
    data object NotReached : HelperAnswer
    /** Something answered, but not the way the program does. */
    data object Strange : HelperAnswer
}

/** The phone's own end of Tailscale. */
interface Tunnel {
    fun find(name: String): List<InetAddress>

    fun connect(to: InetSocketAddress, millis: Int): Socket
}

/**
 * Talks to "Tether Wake": one short question over plain HTTP, which is safe only because
 * Tailscale encrypts what goes through it. So nothing is sent without a [tunnel], or to an
 * address that is not Tailscale's. Every call blocks. Nothing here is ever logged.
 */
class WakeHelper(
    /** `null` while Tailscale is off. */
    private val tunnel: () -> Tunnel?,
    /** What the person entered, or empty. */
    private val entered: () -> String,
) : Helper {
    override fun known() = helperAddress(entered()) != null

    override fun wake(within: Long) = ask(wake = true, within) is HelperAnswer.Wakes

    /** Which PC it wakes, without waking it. */
    fun look(): HelperAnswer = ask(wake = false, CONNECT_MS + ANSWER_MS)

    private fun ask(wake: Boolean, within: Long): HelperAnswer {
        val end = now() + within
        val connected = minOf(end, now() + CONNECT_MS)
        val address = helperAddress(entered()) ?: return HelperAnswer.NotReached
        return try {
            val tunnel = tunnel() ?: return HelperAnswer.NotReached
            val ip = number(address.host) ?: lookUp(tunnel, address.host, left(connected))
            if (ip == null || !isTailscale(ip)) return HelperAnswer.NotReached
            tunnel.connect(InetSocketAddress(ip, address.port), left(connected)).use { socket ->
                socket.getOutputStream().write(helperRequest(wake, ip, address.port))
                read(socket, minOf(end, now() + ANSWER_MS))
            }
        } catch (e: IOException) {
            HelperAnswer.NotReached
        }
    }

    private fun read(socket: Socket, end: Long): HelperAnswer {
        val input = socket.getInputStream()
        val bytes = ByteArray(MOST)
        var have = 0
        while (have < MOST) {
            socket.soTimeout = left(end)
            val more = input.read(bytes, have, MOST - have)
            if (more < 0) return HelperAnswer.Strange
            have += more
            helperAnswer(bytes.copyOf(have))?.let { return it }
        }
        return HelperAnswer.Strange
    }

    /** Android has no time limit of its own for this, so it is waited for from outside. */
    private fun lookUp(tunnel: Tunnel, name: String, millis: Int): InetAddress? {
        val task = FutureTask { tunnel.find(name) }
        Thread(task, "wake-helper").apply { isDaemon = true }.start()
        return try {
            task.get(millis.toLong(), TimeUnit.MILLISECONDS).firstOrNull(::isTailscale)
        } catch (e: ExecutionException) {
            null
        } catch (e: TimeoutException) {
            null
        }
    }

    private fun now() = System.nanoTime() / 1_000_000

    private fun left(end: Long): Int =
        (end - now()).toInt().also { if (it <= 0) throw SocketTimeoutException() }

    companion object {
        /** To find the computer and connect to it, and then for its answer. */
        const val CONNECT_MS = 5_000L
        const val ANSWER_MS = 5_000L
        /** The most an answer may be, head and body together. */
        const val MOST = 4096
        /** The longest name the program takes. */
        const val NAME = 63
    }
}

/** An address as it is written, without asking anybody. */
private fun number(host: String): InetAddress? {
    val parts = host.split('.').mapNotNull { it.toIntOrNull() }
    if (parts.size != 4 || host.count { it == '.' } != 3) return null
    return InetAddress.getByAddress(ByteArray(4) { parts[it].toByte() })
}

/**
 * The whole request. The program refuses hosts it does not know itself by, but always
 * takes its address.
 */
internal fun helperRequest(wake: Boolean, ip: InetAddress, port: Int): ByteArray =
    ((if (wake) "POST /wake" else "GET /state") + " HTTP/1.1\r\n" +
        "Host: ${ip.hostAddress}:$port\r\nX-Tether: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .toByteArray(Charsets.US_ASCII)

/** Reads what has come so far; `null` while there is more to come. */
internal fun helperAnswer(bytes: ByteArray): HelperAnswer? {
    // One character a byte, so the places are the same.
    val text = String(bytes, Charsets.ISO_8859_1)
    val head = text.indexOf("\r\n\r\n")
    if (head < 0) return null
    val lines = text.substring(0, head).split("\r\n")
    // Anything else, a redirect too, is not followed and not read.
    if (!Regex("HTTP/1\\.[01] 200( .*)?").matches(lines[0])) return HelperAnswer.Strange
    val fields = lines.drop(1).map { it.substringBefore(':').lowercase() to it.substringAfter(':', "").trim(' ', '\t') }
    val length = fields.filter { it.first == "content-length" }.map { it.second }.singleOrNull()
        ?.takeIf { it.length in 1..4 && it.all { c -> c in '0'..'9' } }?.toInt()
    val end = head + 4 + (length ?: return HelperAnswer.Strange)
    if (end > WakeHelper.MOST || fields.any { it.first == "transfer-encoding" }) return HelperAnswer.Strange
    if (bytes.size < end) return null
    return pcName(bytes.copyOfRange(head + 4, end))?.let { HelperAnswer.Wakes(it) } ?: HelperAnswer.Strange
}

private fun pcName(body: ByteArray): String? {
    val said = try {
        // Unlike String(), this does not put up with broken letters.
        val text = Charsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(body)).toString()
        runCatching { Json.parseToJsonElement(text).jsonObject }.getOrNull() ?: return null
    } catch (e: CharacterCodingException) {
        return null
    }
    val version = said["v"] as? JsonPrimitive
    fun word(key: String) = (said[key] as? JsonPrimitive)?.takeIf { it.isString }?.content
    if (version == null || version.isString || version.content != "1") return null
    if (word("state") !in setOf("awake", "waking", "asleep")) return null
    return word("name")?.takeIf { name ->
        name.isNotBlank() && name.length <= WakeHelper.NAME * 2 &&
            name.codePointCount(0, name.length) <= WakeHelper.NAME && name.codePoints().noneMatch(::unseen)
    }
}

/** Would not show, or would change how the words around it show. */
private fun unseen(letter: Int): Boolean = when (Character.getType(letter).toByte()) {
    Character.CONTROL, Character.FORMAT, Character.SURROGATE,
    Character.LINE_SEPARATOR, Character.PARAGRAPH_SEPARATOR,
    -> true
    else -> false
}

/**
 * Tailscale on this phone: the VPN in use, if it has an address of Tailscale's range. Without
 * that check, a phone on mobile data could send to a stranger, as phone companies use the same
 * range for their own customers.
 */
class AndroidTailscale(context: Context) : () -> Tunnel? {
    private val manager = context.getSystemService(ConnectivityManager::class.java)

    override fun invoke(): Tunnel? {
        val network = manager.activeNetwork ?: return null
        val vpn = manager.getNetworkCapabilities(network)?.hasTransport(NetworkCapabilities.TRANSPORT_VPN) == true
        val own = manager.getLinkProperties(network)?.linkAddresses.orEmpty()
        if (!vpn || own.none { isTailscale(it.address) }) return null
        // Tied to this network, whatever the rest of the app's sockets are tied to just now.
        return object : Tunnel {
            override fun find(name: String): List<InetAddress> = network.getAllByName(name).toList()

            override fun connect(to: InetSocketAddress, millis: Int): Socket {
                val socket = Socket()
                try {
                    network.bindSocket(socket)
                    socket.connect(to, millis)
                } catch (e: IOException) {
                    socket.close()
                    throw e
                }
                return socket
            }
        }
    }
}
