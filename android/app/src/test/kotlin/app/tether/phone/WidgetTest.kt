package app.tether.phone

import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.RemoteViews
import android.widget.TextView
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import app.tether.phone.data.ThemeChoice
import app.tether.phone.link.Phase
import app.tether.phone.ui.settings.WidgetTile
import app.tether.phone.ui.theme.TetherTheme
import app.tether.phone.widget.TetherWidget
import app.tether.phone.widget.WidgetButton
import app.tether.phone.widget.WidgetButtons
import app.tether.phone.widget.WidgetModel
import app.tether.phone.widget.actionIntent
import app.tether.phone.widget.requestWidget
import app.tether.phone.widget.widgetViews
import app.tether.phone.widget.widgetsPlaced
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf

@RunWith(RobolectricTestRunner::class)
class WidgetTest {
    @get:Rule val compose = createComposeRule()

    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private val manager get() = app.getSystemService(AppWidgetManager::class.java)

    private var chosen by mutableStateOf(WidgetButtons.DEFAULT)
    private var placed by mutableIntStateOf(0)
    private var asked = 0
    private var takesIt = true

    private fun tile() {
        compose.setContent {
            TetherTheme(dark = true) {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    WidgetTile(
                        chosen, placed,
                        add = { asked++; takesIt },
                        toggle = { chosen = WidgetButtons.toggle(chosen, it) },
                    )
                }
            }
        }
        compose.waitForIdle()
    }

    private fun press(text: String) {
        compose.onNodeWithText(text).performScrollTo().performClick()
    }

    private fun pressWithTheClockStill(text: String) {
        compose.onNodeWithText(text).performScrollTo()
        compose.waitForIdle()
        compose.mainClock.autoAdvance = false
        compose.onNodeWithText(text).performClick()
        // With the clock stopped, the screen is not told of the change by itself.
        compose.runOnUiThread { Snapshot.sendApplyNotifications() }
    }

    private fun tap(button: WidgetButton) {
        compose.onNodeWithTag("widget ${button.name}").performScrollTo().performClick()
        compose.waitForIdle()
    }

    private val byHand = "No box? Add it by hand"

    @Test
    fun when_android_will_not_ask_the_steps_by_hand_show_at_once() {
        takesIt = false
        tile()
        pressWithTheClockStill("Add to home screen")
        repeat(3) { compose.mainClock.advanceTimeByFrame() }
        compose.onNodeWithText(byHand, substring = true).assertExists()
        assertEquals(1, asked)
    }

    @Test
    fun when_no_box_comes_the_steps_by_hand_follow_shortly() {
        tile()
        pressWithTheClockStill("Add to home screen")
        compose.mainClock.advanceTimeBy(500)
        compose.onNodeWithText(byHand, substring = true).assertDoesNotExist()
        compose.mainClock.advanceTimeBy(1_500)
        compose.onNodeWithText(byHand, substring = true).assertExists()
    }

    @Test
    fun once_it_is_on_the_home_screen_that_is_said_instead() {
        tile()
        press("Add to home screen")
        compose.waitForIdle()
        compose.runOnUiThread { placed = 1 }
        compose.waitForIdle()
        compose.onNodeWithText("Added. It is on your home screen.").assertExists()
        compose.onNodeWithText(byHand, substring = true).assertDoesNotExist()
        compose.onNodeWithText("Add another").assertExists()
    }

    @Test
    fun a_button_too_many_says_why_nothing_changed() {
        tile()
        assertEquals(WidgetButtons.MAX, chosen.size)
        tap(WidgetButton.Lock)
        assertFalse(WidgetButton.Lock in chosen)
        compose.onNodeWithText("Tap a chosen button first", substring = true).assertExists()
        tap(WidgetButton.Mute)
        compose.onNodeWithText("Tap a chosen button first", substring = true).assertDoesNotExist()
        tap(WidgetButton.Lock)
        assertTrue(WidgetButton.Lock in chosen)
    }

    @Test
    fun the_last_button_cannot_be_taken_off_and_it_says_so() {
        chosen = listOf(WidgetButton.Wake)
        tile()
        tap(WidgetButton.Wake)
        assertEquals(listOf(WidgetButton.Wake), chosen)
        compose.onNodeWithText("The widget needs at least one button.").assertExists()
    }

    @Test
    fun a_home_screen_that_cannot_take_it_is_reported() {
        shadowOf(manager).setRequestPinAppWidgetSupported(false)
        assertFalse(requestWidget(app))
        assertEquals(0, widgetsPlaced(app))
        shadowOf(manager).setRequestPinAppWidgetSupported(true)
        // The stand-in places it at once, as a yes in Android's box would.
        assertTrue(requestWidget(app))
        assertEquals(1, widgetsPlaced(app))
    }

    private fun drawn(model: WidgetModel): View = widgetViews(app, model).apply(app, FrameLayout(app))

    private fun texts(view: View): List<String> = when (view) {
        is TextView -> listOf(view.text.toString())
        is ViewGroup -> (0 until view.childCount).flatMap { texts(view.getChildAt(it)) }
        else -> emptyList()
    }

    @Test
    fun every_button_is_drawn_and_can_be_pressed() {
        val slots = intArrayOf(R.id.button0, R.id.button1, R.id.button2, R.id.button3, R.id.button4)
        WidgetButton.entries.chunked(WidgetButtons.MAX).forEach { buttons ->
            listOf(Phase.Online, Phase.Off).forEach { phase ->
                val view = drawn(WidgetModel(true, "Ali-PC", phase, SampleState, buttons, ThemeChoice.System))
                buttons.indices.forEach { i ->
                    val slot = view.findViewById<View>(slots[i])
                    assertEquals(View.VISIBLE, slot.visibility)
                    assertTrue("${buttons[i]} $phase", slot.hasOnClickListeners())
                }
            }
        }
    }

    @Test
    fun the_picture_in_the_widget_list_can_be_drawn() {
        val view = RemoteViews(app.packageName, R.layout.widget_preview).apply(app, FrameLayout(app))
        assertTrue("Wake" in texts(view))
    }

    @Test
    fun what_a_tap_came_to_is_written_on_the_widget() {
        val id = shadowOf(manager).createWidget(TetherWidget::class.java, R.layout.widget)
        assertEquals(1, widgetsPlaced(app))
        app.sendBroadcast(actionIntent(app, WidgetButton.Sleep))
        // Nothing is paired here, so that is what the tap comes to; no message is needed.
        repeat(200) {
            shadowOf(Looper.getMainLooper()).idle()
            if ("Open Tether to pair" in texts(shadowOf(manager).getViewFor(id))) return
            Thread.sleep(10)
        }
        throw AssertionError(texts(shadowOf(manager).getViewFor(id)).toString())
    }
}
