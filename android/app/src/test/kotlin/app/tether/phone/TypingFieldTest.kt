package app.tether.phone

import android.os.Bundle
import android.os.Parcelable
import android.util.SparseArray
import android.view.KeyEvent
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.activity.ComponentActivity
import app.tether.phone.input.InputEvent
import app.tether.phone.input.InputEvent.Key
import app.tether.phone.input.InputEvent.Text
import app.tether.phone.input.PcKey
import app.tether.phone.ui.keys.TypingField
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf

/** The hidden field, driven the way a phone keyboard drives it. */
@RunWith(RobolectricTestRunner::class)
class TypingFieldTest {
    private val sent = mutableListOf<InputEvent>()
    private lateinit var activity: ComponentActivity
    private lateinit var field: TypingField
    private lateinit var keyboard: InputConnection
    private val info = EditorInfo()

    private val back = Key(PcKey.Backspace)

    @Before
    fun shown() {
        activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
        field = TypingField(activity)
        field.onTyped = { sent.addAll(it) }
        activity.setContentView(field)
        field.requestFocus()
        keyboard = field.onCreateInputConnection(info)!!
    }

    private fun idle() = shadowOf(android.os.Looper.getMainLooper()).idle()

    @Test
    fun the_keyboard_is_told_to_learn_nothing() {
        assertTrue(info.imeOptions and EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING != 0)
        assertFalse(field.isSaveEnabled)
        assertFalse(field.isSaveFromParentEnabled)
    }

    @Test
    fun composing_text_is_told_as_it_changes() {
        keyboard.setComposingText("he", 1)
        keyboard.setComposingText("hel", 1)
        keyboard.commitText("hello ", 1)
        assertEquals(listOf(Text("he"), Text("l"), Text("lo ")), sent)
    }

    @Test
    fun a_word_the_keyboard_corrects_is_taken_back() {
        keyboard.setComposingText("teh", 1)
        keyboard.commitText("the ", 1)
        assertEquals(listOf(Text("teh"), back, back, Text("he ")), sent)
    }

    @Test
    fun backspace_on_an_empty_field_still_reaches_the_pc() {
        keyboard.deleteSurroundingText(1, 0)
        // A keyboard's key event arrives at the field like any other.
        field.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_DEL))
        keyboard.deleteSurroundingTextInCodePoints(1, 0)
        idle()
        assertEquals(listOf(back, back, back), sent)
    }

    @Test
    fun deleting_more_than_the_field_holds_sends_the_rest_too() {
        keyboard.commitText("ab", 1)
        sent.clear()
        keyboard.deleteSurroundingText(5, 0)
        assertEquals(List(5) { back }, sent)
    }

    @Test
    fun after_clearing_nothing_old_is_rewritten() {
        keyboard.commitText("abc", 1)
        field.clear()
        sent.clear()
        assertEquals("", field.text.toString())
        keyboard.commitText("x", 1)
        keyboard.deleteSurroundingText(2, 0)
        // One Backspace takes the x, one is for what was there before on the PC.
        assertEquals(listOf(Text("x"), back, back), sent)
    }

    @Test
    fun a_new_line_is_enter_and_the_field_starts_over() {
        keyboard.commitText("ab", 1)
        keyboard.commitText("\n", 1)
        idle()
        assertEquals(listOf(Text("ab"), Key(PcKey.Enter)), sent)
        assertEquals("", field.text.toString())
    }

    @Test
    fun what_was_typed_is_not_saved_with_the_screen() {
        field.id = 4711
        keyboard.commitText("private words", 1)
        val saved = SparseArray<Parcelable>()
        activity.window.decorView.saveHierarchyState(saved)
        val state = Bundle().apply { putSparseParcelableArray("views", saved) }
        assertEquals(null, saved[4711])
        assertFalse(state.toString().contains("private words"))
    }
}
