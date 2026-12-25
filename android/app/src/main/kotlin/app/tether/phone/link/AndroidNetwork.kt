package app.tether.phone.link

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.NetworkRequest

/**
 * Wi-Fi from [ConnectivityManager]. The process is bound to the Wi-Fi network, so the
 * core's sockets use it even when mobile data is the default (a Wi-Fi without internet).
 */
class AndroidNetwork(context: Context) : Network {
    private val manager = context.getSystemService(ConnectivityManager::class.java)
    private var callback: ConnectivityManager.NetworkCallback? = null

    // allNetworks is deprecated, but it is the one way to ask "is there Wi-Fi" at once.
    override fun useWifi(): Boolean {
        val wifi = wifi()
        manager.bindProcessToNetwork(wifi)
        return wifi != null
    }

    @Suppress("DEPRECATION")
    private fun wifi() = manager.allNetworks.firstOrNull {
        val has = manager.getNetworkCapabilities(it)
        has != null && has.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) &&
            !has.hasTransport(NetworkCapabilities.TRANSPORT_VPN)
    }

    override fun near(addresses: List<String>): Boolean {
        val own = wifi()?.let(manager::getLinkProperties)?.linkAddresses.orEmpty()
        return own.any { link -> addresses.any { sameSubnet(link.address.address, link.prefixLength, it) } }
    }

    override fun watch(onChange: () -> Unit) {
        stopWatching()
        val listener = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: android.net.Network) = onChange()
            override fun onLost(network: android.net.Network) = onChange()
        }
        callback = listener
        manager.registerNetworkCallback(
            NetworkRequest.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI).build(),
            listener,
        )
    }

    override fun stopWatching() {
        callback?.let { manager.unregisterNetworkCallback(it) }
        callback = null
    }
}

/** Whether the dotted [other] lies in the subnet of [own]; only IPv4 is compared. */
internal fun sameSubnet(own: ByteArray, prefix: Int, other: String): Boolean {
    // By hand: InetAddress would look up anything that is not a number.
    val parts = other.split('.').map { it.toIntOrNull() }
    if (own.size != 4 || parts.size != 4 || parts.any { it == null || it !in 0..255 } || prefix !in 8..32) return false
    fun number(bytes: List<Int>) = bytes.fold(0) { all, byte -> (all shl 8) or byte }
    val mask = -1 shl (32 - prefix)
    return number(own.map { it.toInt() and 0xFF }) and mask == number(parts.filterNotNull()) and mask
}
