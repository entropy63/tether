package app.tether.phone.input

import android.content.Context
import android.content.SharedPreferences
import app.tether.phone.ui.keys.PadLayout

/** Everything the person chose for the touchpad. */
data class PadSettings(
    val layout: PadLayout = PadLayout(),
    /** In percent. */
    val sensitivity: Int = 100,
    val smooth: Boolean = false,
) {
    companion object {
        /** From where to where the sensitivity goes. */
        val SENSITIVITY = 50..400
    }
}

/** Kept on this phone, for every PC alike. Reading never fails. */
class TouchpadPrefs(context: Context) {
    private val prefs = context.getSharedPreferences("touchpad", Context.MODE_PRIVATE)

    fun read() = PadSettings(
        PadLayout.of(
            get { getString("order", null) },
            get { getString("hidden", null) },
            get { if (contains("pad_height")) getInt("pad_height", 0) else null },
            get { getString("strip", null) },
        ),
        // Two numbers, not the range: R8 (AGP 9.5.3) makes a class of coerceIn(range) that Android refuses to load.
        (get { getInt("sensitivity", 100) } ?: 100).coerceIn(PadSettings.SENSITIVITY.first, PadSettings.SENSITIVITY.last),
        get { getBoolean("smooth", false) } ?: false,
    )

    /** Something of another type under that name is as good as nothing. */
    private fun <T> get(read: SharedPreferences.() -> T?): T? = runCatching { prefs.read() }.getOrNull()

    fun save(settings: PadSettings) = prefs.edit().apply {
        val (order, hidden, _, strip) = settings.layout.encode()
        putString("order", order)
        putString("hidden", hidden)
        settings.layout.padHeight?.let { putInt("pad_height", it) } ?: remove("pad_height")
        putString("strip", strip)
        putInt("sensitivity", settings.sensitivity)
        putBoolean("smooth", settings.smooth)
    }.apply()
}
