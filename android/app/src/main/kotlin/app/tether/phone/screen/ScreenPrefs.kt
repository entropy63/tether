package app.tether.phone.screen

import android.content.Context
import app.tether.phone.data.PcEntry

/** The preview's own choices, for every PC alike but for [match]. Off until turned on. [pc]: see [PcEntry.suffix]. */
class ScreenPrefs(context: Context, private val pc: String = "") {
    private val prefs = context.getSharedPreferences("screen", Context.MODE_PRIVATE)

    var on: Boolean
        get() = prefs.getBoolean("on", false)
        set(value) = prefs.edit().putBoolean("on", value).apply()

    /** In full screen, a finger touches the PC's screen instead of sliding the pointer. */
    var touch: Boolean
        get() = prefs.getBoolean("touch", false)
        set(value) = prefs.edit().putBoolean("touch", value).apply()

    /**
     * In full screen the PC's monitor takes the phone's shape. Was "fill" before, which is no wish for that.
     * A monitor may not take it, so this is each PC's own, and begins as it was with the first one.
     */
    var match: Boolean
        get() = prefs.getBoolean("match$pc", prefs.getBoolean("match", false))
        set(value) = prefs.edit().putBoolean("match$pc", value).apply()

    /** That PC is gone. */
    fun forget() = prefs.edit().remove("match$pc").apply()

    /** Kept apart for networks that count bytes, so mobile data stays frugal. */
    fun quality(metered: Boolean): Quality {
        val start = if (metered) Quality.METERED else Quality.WIFI
        val at = if (metered) "metered_" else ""
        val height = prefs.getInt("${at}height", start.height)
        val fps = prefs.getInt("${at}fps", start.fps)
        return Quality(
            height.takeIf { it in Quality.HEIGHTS } ?: start.height,
            fps.takeIf { it in Quality.RATES } ?: start.fps,
        )
    }

    fun save(metered: Boolean, quality: Quality) {
        val at = if (metered) "metered_" else ""
        prefs.edit().putInt("${at}height", quality.height).putInt("${at}fps", quality.fps).apply()
    }
}
