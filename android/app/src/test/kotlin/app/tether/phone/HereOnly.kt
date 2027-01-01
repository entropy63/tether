package app.tether.phone

import org.junit.Assert.assertFalse
import java.net.Inet4Address
import java.net.InetSocketAddress
import java.net.NetworkInterface
import java.net.Socket
import java.util.Base64

/**
 * A pretend PC is reached from this machine only, whatever else has an address here. One that listens on the
 * network makes Windows ask about its firewall, again in every folder it is built in.
 */
internal fun assertListensHereOnly(qr: String) {
    val code = String(Base64.getUrlDecoder().decode(qr.trim().substringAfter(':')))
    val port = Regex("\"p\":(\\d+)").find(code)!!.groupValues[1].toInt()
    val here = NetworkInterface.getNetworkInterfaces().toList().flatMap { it.inetAddresses.toList() }
        .filterIsInstance<Inet4Address>().filterNot { it.isLoopbackAddress }
    for (address in here) {
        val reached = runCatching { Socket().use { it.connect(InetSocketAddress(address, port), 500) } }.isSuccess
        assertFalse("the pretend PC listens on the network", reached)
    }
}
