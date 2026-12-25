package app.tether.phone.link

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.NetworkRequest

/**
 * The phone's networks from [ConnectivityManager]. For the home addresses the process
 * is bound to the Wi-Fi, so the core's sockets use it even when mobile data is the
 * default (a Wi-Fi without internet); otherwise they go the normal way, which is where
 * a VPN such as Tailscale is.
 */
class AndroidNetwork(context: Context) : Network {
    private val manager = context.getSystemService(ConnectivityManager::class.java)
    private var callbacks = emptyList<ConnectivityManager.NetworkCallback>()

    override fun useWifi(): Boolean {
        val wifi = wifi()
        manager.bindProcessToNetwork(wifi)
        return wifi != null
    }

    override fun useDefault() {
        manager.bindProcessToNetwork(null)
    }

    override fun online(): Boolean = physical().any {
        it.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
            it.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) ||
            it.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
    }

    override fun vpn(): Boolean = all().any {
        manager.getNetworkCapabilities(it)?.hasTransport(NetworkCapabilities.TRANSPORT_VPN) == true
    }

    // Asked of the networks under a VPN: a VPN often calls itself metered on any of them.
    override fun metered(): Boolean = physical().none {
        (it.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) || it.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)) &&
            it.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
    }

    // allNetworks is deprecated, but it is the one way to ask "what is there" at once.
    @Suppress("DEPRECATION")
    private fun all() = manager.allNetworks

    private fun physical() = all().mapNotNull(manager::getNetworkCapabilities)
        .filterNot { it.hasTransport(NetworkCapabilities.TRANSPORT_VPN) }

    private fun wifi() = all().firstOrNull {
        val has = manager.getNetworkCapabilities(it)
        has != null && has.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) &&
            !has.hasTransport(NetworkCapabilities.TRANSPORT_VPN)
    }

    override fun near(addresses: List<String>): Boolean {
        val own = wifi()?.let(manager::getLinkProperties)?.linkAddresses.orEmpty()
        return own.any { link -> addresses.any { sameSubnet(link.address.address, link.prefixLength, it) } }
    }

    // Only real changes: registering reports what is there already, which is no news.
    override fun watch(onChange: () -> Unit) {
        stopWatching()
        val wifis = HashSet(all().filter { manager.getNetworkCapabilities(it)?.isHomeKind() == true })
        var usual = manager.activeNetwork
        val wifi = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: android.net.Network) {
                if (wifis.add(network)) onChange()
            }

            override fun onLost(network: android.net.Network) {
                wifis.remove(network)
                onChange()
            }
        }
        // Mobile data coming or going, and a VPN switched on or off.
        val default = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: android.net.Network) {
                if (network == usual) return
                usual = network
                onChange()
            }

            override fun onLost(network: android.net.Network) {
                usual = null
                onChange()
            }
        }
        callbacks = listOf(wifi, default)
        manager.registerNetworkCallback(
            NetworkRequest.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI).build(),
            wifi,
        )
        manager.registerDefaultNetworkCallback(default)
    }

    override fun stopWatching() {
        callbacks.forEach(manager::unregisterNetworkCallback)
        callbacks = emptyList()
    }

    private fun NetworkCapabilities.isHomeKind() =
        hasTransport(NetworkCapabilities.TRANSPORT_WIFI) && !hasTransport(NetworkCapabilities.TRANSPORT_VPN)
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
