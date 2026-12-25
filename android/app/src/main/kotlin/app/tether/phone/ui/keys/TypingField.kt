package app.tether.phone.ui.keys

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Color
import android.os.LocaleList
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputConnectionWrapper
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import java.util.Locale
import app.tether.phone.input.InputEvent
import app.tether.phone.input.PcKey
import app.tether.phone.input.Typing

/**
 * The invisible field the phone's keyboard writes into, for the PC. What is in it is
 * never saved, never offered to autofill, never learned by the keyboard and never
 * logged. Each change is told as the difference to what was there before.
 */
// Not a field on the screen: no AppCompat, and nothing to announce or autofill.
@SuppressLint("AppCompatCustomView")
class TypingField(context: Context) : EditText(context) {
    var onTyped: (List<InputEvent>) -> Unit = {}

    /** What the PC has been told this field holds. */
    private var told = ""
    private var quiet = false

    init {
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or
            InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        imeOptions = OPTIONS
        isSaveEnabled = false
        isSaveFromParentEnabled = false
        importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
        // Nor is it for Android's screen reading for suggestions.
        importantForContentCapture = View.IMPORTANT_FOR_CONTENT_CAPTURE_NO
        background = null
        setTextColor(Color.TRANSPARENT)
        // A blinking cursor nobody sees would still redraw the screen.
        isCursorVisible = false
        setPadding(0, 0, 0, 0)
        addTextChangedListener(
            object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
                override fun afterTextChanged(s: Editable) = changed(s.toString())
            },
        )
    }

    private fun changed(now: String) {
        if (quiet) return
        val events = Typing.events(told, now)
        told = now
        if (events.isNotEmpty()) onTyped(events)
        // Nothing before a new line is edited again, and a long text need not be kept.
        if (events.any { it == InputEvent.Key(PcKey.Enter) } || now.length > KEEP_AT_MOST) post(::clear)
    }

    /**
     * Forget what was typed, without telling the PC: after a click or a key the caret
     * there may be somewhere else, and the keyboard must not rewrite old words.
     */
    fun clear() {
        if (told.isEmpty() && text.isEmpty()) return
        quiet = true
        setText("")
        quiet = false
        told = ""
        context.getSystemService(InputMethodManager::class.java).restartInput(this)
    }

    /** Ask the keyboard for English while a shortcut is being typed. Not every one listens. */
    fun latin(on: Boolean) {
        val options = if (on) OPTIONS or EditorInfo.IME_FLAG_FORCE_ASCII else OPTIONS
        if (imeOptions == options) return
        imeOptions = options
        imeHintLocales = if (on) LocaleList(Locale.ENGLISH) else null
        context.getSystemService(InputMethodManager::class.java).restartInput(this)
    }

    fun show() {
        requestFocus()
        context.getSystemService(InputMethodManager::class.java).showSoftInput(this, 0)
    }

    fun hide() {
        context.getSystemService(InputMethodManager::class.java).hideSoftInputFromWindow(windowToken, 0)
        // Or Android brings the keyboard back by itself the next time the app is opened.
        clearFocus()
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        val key = when (keyCode) {
            KeyEvent.KEYCODE_ESCAPE -> PcKey.Escape
            KeyEvent.KEYCODE_TAB -> PcKey.Tab
            KeyEvent.KEYCODE_FORWARD_DEL -> PcKey.Delete.takeIf { selectionEnd >= text.length }
            // With something before the caret the field itself takes it, and tells.
            KeyEvent.KEYCODE_DEL -> PcKey.Backspace.takeIf { selectionStart <= 0 && selectionEnd <= 0 }
            else -> null
        } ?: return super.onKeyDown(keyCode, event)
        onTyped(listOf(InputEvent.Key(key)))
        return true
    }

    /** How much there is for the keyboard to delete before the caret. */
    private fun beforeCaret(): Int {
        val composing = BaseInputConnection.getComposingSpanStart(text)
        val caret = minOf(selectionStart, selectionEnd)
        return (if (composing >= 0) minOf(caret, composing) else caret).coerceAtLeast(0)
    }

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection? {
        val target = super.onCreateInputConnection(outAttrs) ?: return null
        // A keyboard asked to delete where the field has nothing still means the PC.
        return object : InputConnectionWrapper(target, false) {
            private fun past(extra: Int) {
                if (extra > 0) onTyped(List(minOf(extra, KEEP_AT_MOST)) { InputEvent.Key(PcKey.Backspace) })
            }

            override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
                val extra = beforeLength - beforeCaret()
                val done = super.deleteSurroundingText(beforeLength, afterLength)
                past(extra)
                return done
            }

            override fun deleteSurroundingTextInCodePoints(beforeLength: Int, afterLength: Int): Boolean {
                val there = beforeCaret()
                val extra = beforeLength - Character.codePointCount(text, 0, there)
                val done = super.deleteSurroundingTextInCodePoints(beforeLength, afterLength)
                past(extra)
                return done
            }
        }
    }

    private companion object {
        const val KEEP_AT_MOST = 2_000
        const val OPTIONS = EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING or EditorInfo.IME_FLAG_NO_EXTRACT_UI or
            EditorInfo.IME_FLAG_NO_FULLSCREEN
    }
}
