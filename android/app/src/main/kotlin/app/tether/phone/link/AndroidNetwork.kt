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
    @Suppress("DEPRECATION")
    override fun useWifi(): Boolean {
        val wifi = manager.allNetworks.firstOrNull {
            val has = manager.getNetworkCapabilities(it)
            has != null && has.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) &&
                !has.hasTransport(NetworkCapabilities.TRANSPORT_VPN)
        }
        manager.bindProcessToNetwork(wifi)
        return wifi != null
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
