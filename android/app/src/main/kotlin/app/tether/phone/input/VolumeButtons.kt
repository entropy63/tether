package app.tether.phone.input

import android.view.KeyEvent

/** An activity that lets someone else have the volume buttons before Android gets them. */
interface GivesVolumeKeys {
    /** Says whether it took the key. */
    var volumeKeys: ((KeyEvent) -> Boolean)?
}

/** Volume up as the left mouse button and volume down as the right one, for as long as they are held. */
class VolumeButtons(private val out: (InputEvent) -> Unit) {
    /** The ones whose press was taken: all the rest of it is too, or the sound would change after all. */
    private val pressed = HashSet<Int>()

    /** Whether it was taken. A press begins only when [allowed]. */
    fun key(event: KeyEvent, allowed: Boolean): Boolean {
        val code = event.keyCode
        val button = when (code) {
            KeyEvent.KEYCODE_VOLUME_UP -> MouseButton.Left
            KeyEvent.KEYCODE_VOLUME_DOWN -> MouseButton.Right
            else -> return false
        }
        when (event.action) {
            KeyEvent.ACTION_DOWN -> {
                if (event.repeatCount > 0) return code in pressed
                pressed.remove(code)
                if (!allowed) return false
                pressed.add(code)
                out(InputEvent.Button(button, true))
            }
            KeyEvent.ACTION_UP -> {
                if (!pressed.remove(code)) return false
                out(InputEvent.Button(button, false))
            }
        }
        return true
    }
}
