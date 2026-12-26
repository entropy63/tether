package app.tether.phone.input

import android.view.KeyEvent

/** An activity whose volume buttons a page may have before Android gets them. */
interface GivesVolumeKeys {
    val volumeButtons: VolumeButtons
}

/**
 * Volume up as the left mouse button and volume down as the right one, for as long as they are held.
 * It outlives the pages: a press that was taken is taken to its end, or the sound would change after all.
 */
class VolumeButtons {
    /** Who has them now: whether a press may begin, and where it goes. */
    class Page(val allowed: () -> Boolean, val out: (InputEvent) -> Unit)

    var page: Page? = null

    /** The ones whose press was taken, and by whom. */
    private val pressed = HashMap<Int, Page>()

    /** Whether it was taken. */
    fun key(event: KeyEvent): Boolean {
        val code = event.keyCode
        val button = when (code) {
            KeyEvent.KEYCODE_VOLUME_UP -> MouseButton.Left
            KeyEvent.KEYCODE_VOLUME_DOWN -> MouseButton.Right
            else -> return false
        }
        // Those of a headset or a remote are not on the phone in the hand.
        if (event.device?.isExternal == true) return false
        when (event.action) {
            KeyEvent.ACTION_DOWN -> {
                if (event.repeatCount > 0) return code in pressed
                pressed.remove(code)
                val now = page?.takeIf { it.allowed() } ?: return false
                pressed[code] = now
                now.out(InputEvent.Button(button, true))
            }
            KeyEvent.ACTION_UP -> {
                val from = pressed.remove(code) ?: return false
                // A page that was left has let go already.
                if (from === page) from.out(InputEvent.Button(button, false))
            }
        }
        return true
    }
}
