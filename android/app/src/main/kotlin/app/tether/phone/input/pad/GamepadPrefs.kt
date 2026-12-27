package app.tether.phone.input.pad

import android.content.Context
import android.content.SharedPreferences
import androidx.core.content.edit

/** Everything the person chose for the gamepad. */
data class GamepadSettings(
    val size: ButtonSize = ButtonSize.Medium,
    /** In percent: with more of it a shorter way of the thumb is a full push. */
    val feel: Int = 100,
    val vibrate: Boolean = true,
    val tick: Boolean = true,
    /** While LT is held, turning the phone is added to the right stick. */
    val aim: Boolean = false,
    /** The PC's screen behind the buttons. */
    val behind: Boolean = false,
) {
    companion object {
        const val FEEL_LEAST = 50
        const val FEEL_MOST = 150
    }
}

/** Kept on this phone, for every PC alike. Reading never fails. */
class GamepadPrefs(context: Context) {
    private val prefs = context.getSharedPreferences("gamepad", Context.MODE_PRIVATE)

    fun read(): GamepadSettings {
        val size = get { getString("size", null) }
        return GamepadSettings(
            ButtonSize.entries.firstOrNull { it.id == size } ?: ButtonSize.Medium,
            // Two numbers, not a range, as in TouchpadPrefs.
            (get { getInt("feel", 100) } ?: 100).coerceIn(GamepadSettings.FEEL_LEAST, GamepadSettings.FEEL_MOST),
            vibrate = get { getBoolean("vibrate", true) } ?: true,
            tick = get { getBoolean("tick", true) } ?: true,
            aim = get { getBoolean("aim", false) } ?: false,
            behind = get { getBoolean("behind", false) } ?: false,
        )
    }

    /** Something of another type under that name is as good as nothing. */
    private fun <T> get(read: SharedPreferences.() -> T?): T? = runCatching { prefs.read() }.getOrNull()

    fun save(settings: GamepadSettings) = prefs.edit {
        putString("size", settings.size.id)
        putInt("feel", settings.feel)
        putBoolean("vibrate", settings.vibrate)
        putBoolean("tick", settings.tick)
        putBoolean("aim", settings.aim)
        putBoolean("behind", settings.behind)
    }

    /** What is said on the first visit has been said. */
    var visited: Boolean
        get() = get { getBoolean("visited", false) } ?: false
        set(value) = prefs.edit { putBoolean("visited", value) }
}
