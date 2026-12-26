package app.tether.phone.input

import android.content.Context
import android.content.SharedPreferences
import androidx.core.content.edit

/** When the pointer follows the phone: while a finger rests on the circle, or from one tap to the next. */
enum class AirMove(val id: String) { Hold("hold"), Toggle("toggle") }

/** What clicks: taps on the screen, or the phone's volume buttons. */
enum class AirClick(val id: String) { Screen("screen"), Volume("volume") }

/** Everything the person chose for the air mouse. */
data class AirSettings(
    val move: AirMove = AirMove.Hold,
    val click: AirClick = AirClick.Screen,
    /** In percent; the touchpad has its own. */
    val speed: Int = 100,
) {
    companion object {
        /** From where to where the speed goes. */
        val SPEED = 50..400
    }
}

/** Kept on this phone, for every PC alike. Reading never fails. Whether it is on is not kept. */
class AirPrefs(context: Context) {
    private val prefs = context.getSharedPreferences("air_mouse", Context.MODE_PRIVATE)

    fun read(): AirSettings {
        val move = get { getString("move", null) }
        val click = get { getString("click", null) }
        return AirSettings(
            AirMove.entries.firstOrNull { it.id == move } ?: AirMove.Hold,
            AirClick.entries.firstOrNull { it.id == click } ?: AirClick.Screen,
            // Two numbers, not the range, as in TouchpadPrefs.
            (get { getInt("speed", 100) } ?: 100).coerceIn(AirSettings.SPEED.first, AirSettings.SPEED.last),
        )
    }

    /** Something of another type under that name is as good as nothing. */
    private fun <T> get(read: SharedPreferences.() -> T?): T? = runCatching { prefs.read() }.getOrNull()

    fun save(settings: AirSettings) = prefs.edit {
        putString("move", settings.move.id)
        putString("click", settings.click.id)
        putInt("speed", settings.speed)
    }
}
