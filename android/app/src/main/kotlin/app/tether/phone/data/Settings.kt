package app.tether.phone.data

import android.content.Context
import app.tether.phone.ui.home.HomeLayout
import app.tether.phone.ui.home.HomeLayouts
import app.tether.phone.widget.WidgetButton
import app.tether.phone.widget.WidgetButtons
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

enum class ThemeChoice { System, Dark, Black, Light }

/** What a call for the camera does while the phone is locked. */
enum class CameraLocked { TurnOn, Ask }

data class Prefs(
    val theme: ThemeChoice = ThemeChoice.System,
    val widgetButtons: List<WidgetButton> = WidgetButtons.DEFAULT,
    /** What each small widget holds, by Android's id for it. */
    val smallWidgets: Map<Int, List<WidgetButton>> = emptyMap(),
    /** The permissions step has been seen. */
    val setupSeen: Boolean = false,
    /** Copies go to the PC and come from it. */
    val sync: Boolean = true,
    /** Private copies are shown as dots until asked for. */
    val dots: Boolean = true,
    /** The clipboard screen asks for the fingerprint (or screen lock) first. */
    val lockHistory: Boolean = true,
    /** The paired PC may play, pause, skip and set the volume here, while sync is on. */
    val pcSound: Boolean = true,
    /** The PC may show what this phone plays, if Android allows it too. */
    val pcSong: Boolean = false,
    /** Programs on the paired PC may turn on this phone's camera, at home. */
    val camera: Boolean = false,
    val cameraLocked: CameraLocked = CameraLocked.TurnOn,
    /** Signs when the camera goes on, each once. */
    val cameraLight: Boolean = false,
    val cameraVibrate: Boolean = false,
    /** The boxes of Home, for a narrow page and for a wide one. */
    val home: HomeLayouts = HomeLayouts(),
)

class Settings(context: Context) {
    private val store = context.getSharedPreferences("settings", Context.MODE_PRIVATE)
    private val _prefs = MutableStateFlow(load())
    val prefs: StateFlow<Prefs> = _prefs.asStateFlow()

    private fun load() = Prefs(
        theme = ThemeChoice.entries.firstOrNull { it.name == store.getString(THEME, null) } ?: ThemeChoice.System,
        widgetButtons = WidgetButtons.decode(store.getString(WIDGET, null)),
        smallWidgets = store.all.keys.filter { it.startsWith(SMALL) }.mapNotNull { key ->
            val id = key.removePrefix(SMALL).toIntOrNull() ?: return@mapNotNull null
            val buttons = WidgetButtons.read(store.getString(key, null))
            if (buttons.isEmpty()) null else id to buttons
        }.toMap(),
        setupSeen = store.getBoolean(SETUP, false),
        sync = store.getBoolean(SYNC, true),
        dots = store.getBoolean(DOTS, true),
        lockHistory = store.getBoolean(LOCK, true),
        pcSound = store.getBoolean(PC_SOUND, true),
        pcSong = store.getBoolean(PC_SONG, false),
        camera = store.getBoolean(CAMERA, false),
        cameraLocked = CameraLocked.entries.firstOrNull { it.name == store.getString(CAMERA_LOCKED, null) }
            ?: CameraLocked.TurnOn,
        cameraLight = store.getBoolean(CAMERA_LIGHT, false),
        cameraVibrate = store.getBoolean(CAMERA_VIBRATE, false),
        home = HomeLayouts(
            HomeLayout.decode(store.getString(HOME_ONE, null), HomeLayout.ONE),
            HomeLayout.decode(store.getString(HOME_TWO, null), HomeLayout.TWO),
        ),
    )

    fun setTheme(theme: ThemeChoice) = save { putString(THEME, theme.name) }

    fun setWidgetButtons(buttons: List<WidgetButton>) =
        save { putString(WIDGET, WidgetButtons.encode(buttons)) }

    fun setSmallWidget(id: Int, buttons: List<WidgetButton>) =
        save { putString(SMALL + id, WidgetButtons.encode(buttons)) }

    fun forgetWidget(id: Int) = save { remove(SMALL + id) }

    fun setSetupSeen() = save { putBoolean(SETUP, true) }

    fun setSync(on: Boolean) = save { putBoolean(SYNC, on) }

    fun setDots(on: Boolean) = save { putBoolean(DOTS, on) }

    fun setLockHistory(on: Boolean) = save { putBoolean(LOCK, on) }

    fun setPcSound(on: Boolean) = save { putBoolean(PC_SOUND, on) }

    fun setPcSong(on: Boolean) = save { putBoolean(PC_SONG, on) }

    /** The switch as the rest of the app has acted on it. */
    var cameraWas: Boolean
        get() = store.getBoolean(CAMERA_WAS, false)
        set(value) = store.edit().putBoolean(CAMERA_WAS, value).apply()

    fun setCamera(on: Boolean) = save { putBoolean(CAMERA, on) }


    fun setCameraLocked(locked: CameraLocked) = save { putString(CAMERA_LOCKED, locked.name) }

    fun setCameraLight(on: Boolean) = save { putBoolean(CAMERA_LIGHT, on) }

    fun setCameraVibrate(on: Boolean) = save { putBoolean(CAMERA_VIBRATE, on) }

    fun setHome(layout: HomeLayout) =
        save { putString(if (layout.columns.size == 2) HOME_TWO else HOME_ONE, layout.encode()) }

    private fun save(edit: android.content.SharedPreferences.Editor.() -> Unit) {
        store.edit().apply(edit).apply()
        _prefs.value = load()
    }

    private companion object {
        const val THEME = "theme"
        const val WIDGET = "widget_buttons"
        const val SMALL = "small_widget_"
        const val SETUP = "setup_seen"
        const val SYNC = "clip_sync"
        const val DOTS = "clip_dots"
        const val LOCK = "clip_lock"
        const val PC_SOUND = "pc_sound"
        const val PC_SONG = "pc_song"
        const val CAMERA = "camera"
        const val CAMERA_WAS = "camera_was"
        const val CAMERA_LOCKED = "camera_locked"
        const val CAMERA_LIGHT = "camera_light"
        const val CAMERA_VIBRATE = "camera_vibrate"
        const val HOME_ONE = "home_one"
        const val HOME_TWO = "home_two"
    }
}
