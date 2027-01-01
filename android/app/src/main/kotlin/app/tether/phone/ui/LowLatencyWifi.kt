package app.tether.phone.ui

import android.content.Context
import android.net.wifi.WifiManager
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.LifecycleStartEffect

/** Wi-Fi power saving adds a delay to every move; off while this is on the screen. */
@Composable
internal fun LowLatencyWifi() {
    val context = LocalContext.current.applicationContext
    LifecycleStartEffect(context) {
        val lock = runCatching {
            (context.getSystemService(Context.WIFI_SERVICE) as WifiManager)
                .createWifiLock(WifiManager.WIFI_MODE_FULL_LOW_LATENCY, "tether:input")
                .apply { acquire() }
        }.getOrNull()
        onStopOrDispose { lock?.takeIf { it.isHeld }?.release() }
    }
}
