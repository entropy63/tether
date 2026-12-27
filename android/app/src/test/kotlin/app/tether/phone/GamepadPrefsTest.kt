package app.tether.phone

import android.content.Context
import app.tether.phone.input.pad.ButtonSize
import app.tether.phone.input.pad.GamepadPrefs
import app.tether.phone.input.pad.GamepadSettings
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

@RunWith(RobolectricTestRunner::class)
class GamepadPrefsTest {
    private val context: Context get() = RuntimeEnvironment.getApplication()

    @Test
    fun at_first_it_is_as_drawn_and_every_choice_is_kept() {
        val first = GamepadPrefs(context).read()
        assertEquals(GamepadSettings(ButtonSize.Medium, 100, vibrate = true, tick = true, aim = false, behind = false), first)
        val other = GamepadSettings(ButtonSize.Large, 140, vibrate = false, tick = false, aim = true, behind = true)
        GamepadPrefs(context).save(other)
        assertEquals(other, GamepadPrefs(context).read())
        assertFalse(GamepadPrefs(context).visited)
        GamepadPrefs(context).visited = true
        assertTrue(GamepadPrefs(context).visited)
    }

    @Test
    fun what_makes_no_sense_is_as_good_as_nothing() {
        context.getSharedPreferences("gamepad", Context.MODE_PRIVATE).edit()
            .putString("size", "huge").putInt("feel", 900).putString("vibrate", "yes").putInt("visited", 1).commit()
        assertEquals(GamepadSettings(feel = 150), GamepadPrefs(context).read())
        assertFalse(GamepadPrefs(context).visited)
    }
}
