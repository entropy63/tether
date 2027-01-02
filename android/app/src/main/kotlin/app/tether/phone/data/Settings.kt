package app.tether.phone.data

import android.content.Context
import app.tether.phone.clip.SaveIn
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
    /** The switch for sync. Whether it may run is [sync]. */
    val syncSwitch: Boolean = true,
    /** "Stop Tether in the background": nothing runs or starts by itself. The switches keep what they say. */
    val stopped: Boolean = false,
    /** Private copies are shown as dots until asked for. */
    val dots: Boolean = true,
    /** The clipboard screen asks for the fingerprint (or screen lock) first. */
    val lockHistory: Boolean = true,
    /** The paired PC may play, pause, skip and set the volume here, while sync is on. */
    val pcSound: Boolean = true,
    /** The PC may show what this phone plays, if Android allows it too. */
    val pcSong: Boolean = false,
    /** One notice when a download on the PC has finished. */
    val tellDownloads: Boolean = true,
    /** Where files from the PC are saved. */
    val saveIn: SaveIn = SaveIn.Tether,
    /** The switch "Use as the PC's camera", as the person left it: see [camera]. */
    val cameraSwitch: Boolean = false,
    val cameraLocked: CameraLocked = CameraLocked.TurnOn,
    /** Signs when the camera goes on, each once. */
    val cameraLight: Boolean = false,
    val cameraVibrate: Boolean = false,
    /** Recordings on the PC may have the sound of this phone. */
    val cameraSound: Boolean = false,
    /** The boxes of Home, for a narrow page and for a wide one. */
    val home: HomeLayouts = HomeLayouts(),
) {
    /** Copies go to the PC and come from it, and the PC may call this phone. */
    val sync get() = syncSwitch && !stopped

    /** Programs on the paired PC may turn on this phone's camera, at home. */
    val camera get() = cameraSwitch && !stopped
}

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
        syncSwitch = store.getBoolean(SYNC, true),
        stopped = store.getBoolean(STOPPED, false),
        dots = store.getBoolean(DOTS, true),
        lockHistory = store.getBoolean(LOCK, true),
        pcSound = store.getBoolean(PC_SOUND, true),
        pcSong = store.getBoolean(PC_SONG, false),
        tellDownloads = store.getBoolean(TELL_DOWNLOADS, true),
        saveIn = when (val where = store.getString(SAVE_IN, null)) {
            null -> SaveIn.Tether
            SAVE_IN_DOWNLOAD -> SaveIn.Download
            else -> SaveIn.Folder(where, store.getString(SAVE_IN_NAME, null).orEmpty())
        },
        cameraSwitch = store.getBoolean(CAMERA, false),
        cameraLocked = CameraLocked.entries.firstOrNull { it.name == store.getString(CAMERA_LOCKED, null) }
            ?: CameraLocked.TurnOn,
        cameraLight = store.getBoolean(CAMERA_LIGHT, false),
        cameraVibrate = store.getBoolean(CAMERA_VIBRATE, false),
        cameraSound = store.getBoolean(CAMERA_SOUND, false),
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

    fun forgetWidget(id: Int) = save {
        remove(SMALL + id)
        remove(WIDGET_PC + id)
    }

    /** The PC that a widget of any kind is for; `null`: it is from before there were several. */
    fun widgetPc(id: Int): String? = store.getString(WIDGET_PC + id, null)

    fun setWidgetPc(id: Int, pc: String) = store.edit().putString(WIDGET_PC + id, pc).apply()

    /** The widgets of one PC are another's from now on; `null`: nobody's in particular. */
    @Synchronized
    fun giveWidgets(was: String, now: String?) {
        val theirs = store.all.filter { (key, value) -> key.startsWith(WIDGET_PC) && value == was }.keys
        if (theirs.isEmpty()) return
        // Written at once: the list of the PCs is next, and does not come back to this.
        store.edit().apply { theirs.forEach { if (now == null) remove(it) else putString(it, now) } }.commit()
    }

    fun setSetupSeen() = save { putBoolean(SETUP, true) }

    fun setSync(on: Boolean) = save { putBoolean(SYNC, on) }

    fun setStopped(stopped: Boolean) = save { putBoolean(STOPPED, stopped) }

    fun setDots(on: Boolean) = save { putBoolean(DOTS, on) }

    fun setLockHistory(on: Boolean) = save { putBoolean(LOCK, on) }

    fun setPcSound(on: Boolean) = save { putBoolean(PC_SOUND, on) }

    fun setPcSong(on: Boolean) = save { putBoolean(PC_SONG, on) }

    fun setTellDownloads(on: Boolean) = save { putBoolean(TELL_DOWNLOADS, on) }

    fun setSaveIn(where: SaveIn) = save {
        putString(
            SAVE_IN,
            when (where) {
                SaveIn.Tether -> null
                SaveIn.Download -> SAVE_IN_DOWNLOAD
                is SaveIn.Folder -> where.tree
            },
        )
        putString(SAVE_IN_NAME, (where as? SaveIn.Folder)?.name)
    }

    /** The switch as the rest of the app has seen it pressed. */
    var cameraWas: Boolean
        get() = store.getBoolean(CAMERA_WAS, false)
        set(value) = store.edit().putBoolean(CAMERA_WAS, value).apply()

    fun setCamera(on: Boolean) = save { putBoolean(CAMERA, on) }

    fun setCameraLocked(locked: CameraLocked) = save { putString(CAMERA_LOCKED, locked.name) }

    fun setCameraLight(on: Boolean) = save { putBoolean(CAMERA_LIGHT, on) }

    fun setCameraVibrate(on: Boolean) = save { putBoolean(CAMERA_VIBRATE, on) }

    fun setCameraSound(on: Boolean) = save { putBoolean(CAMERA_SOUND, on) }

    fun setHome(layout: HomeLayout) =
        save { putString(if (layout.columns.size == 2) HOME_TWO else HOME_ONE, layout.encode()) }

    @Synchronized
    private fun save(edit: android.content.SharedPreferences.Editor.() -> Unit) {
        store.edit().apply(edit).apply()
        _prefs.value = load()
    }

    private companion object {
        const val THEME = "theme"
        const val WIDGET = "widget_buttons"
        const val SMALL = "small_widget_"
        const val WIDGET_PC = "widget_pc_"
        const val SETUP = "setup_seen"
        const val SYNC = "clip_sync"
        const val STOPPED = "background_stopped"
        const val DOTS = "clip_dots"
        const val LOCK = "clip_lock"
        const val PC_SOUND = "pc_sound"
        const val PC_SONG = "pc_song"
        const val TELL_DOWNLOADS = "tell_downloads"
        const val SAVE_IN = "save_in"
        const val SAVE_IN_NAME = "save_in_name"
        const val SAVE_IN_DOWNLOAD = "download"
        const val CAMERA = "camera"
        const val CAMERA_WAS = "camera_was"
        const val CAMERA_LOCKED = "camera_locked"
        const val CAMERA_LIGHT = "camera_light"
        const val CAMERA_VIBRATE = "camera_vibrate"
        const val CAMERA_SOUND = "camera_sound"
        const val HOME_ONE = "home_one"
        const val HOME_TWO = "home_two"
    }
}
