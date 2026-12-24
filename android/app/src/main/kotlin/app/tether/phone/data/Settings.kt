package app.tether.phone.data

import android.content.Context
import app.tether.phone.widget.WidgetButton
import app.tether.phone.widget.WidgetButtons
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

enum class ThemeChoice { System, Dark, Light }

data class Prefs(
    val theme: ThemeChoice = ThemeChoice.System,
    val widgetButtons: List<WidgetButton> = WidgetButtons.DEFAULT,
    /** The permissions step has been seen. */
    val setupSeen: Boolean = false,
)

class Settings(context: Context) {
    private val store = context.getSharedPreferences("settings", Context.MODE_PRIVATE)
    private val _prefs = MutableStateFlow(load())
    val prefs: StateFlow<Prefs> = _prefs.asStateFlow()

    private fun load() = Prefs(
        theme = ThemeChoice.entries.firstOrNull { it.name == store.getString(THEME, null) } ?: ThemeChoice.System,
        widgetButtons = WidgetButtons.decode(store.getString(WIDGET, null)),
        setupSeen = store.getBoolean(SETUP, false),
    )

    fun setTheme(theme: ThemeChoice) = save { putString(THEME, theme.name) }

    fun setWidgetButtons(buttons: List<WidgetButton>) =
        save { putString(WIDGET, WidgetButtons.encode(buttons)) }

    fun setSetupSeen() = save { putBoolean(SETUP, true) }

    private fun save(edit: android.content.SharedPreferences.Editor.() -> Unit) {
        store.edit().apply(edit).apply()
        _prefs.value = load()
    }

    private companion object {
        const val THEME = "theme"
        const val WIDGET = "widget_buttons"
        const val SETUP = "setup_seen"
    }
}
