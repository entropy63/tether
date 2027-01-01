package app.tether.phone

import android.appwidget.AppWidgetManager
import android.content.Intent
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import app.tether.phone.data.ThemeChoice
import app.tether.phone.link.Phase
import app.tether.phone.ui.settings.SmallWidgetTile
import app.tether.phone.ui.theme.TetherTheme
import app.tether.phone.widget.PlacedSmall
import app.tether.phone.widget.ConfirmActivity
import app.tether.phone.widget.EXTRA_BUTTON
import app.tether.phone.widget.EXTRA_CHOSEN
import app.tether.phone.widget.PinnedReceiver
import app.tether.phone.widget.OneWidget
import app.tether.phone.widget.PickActivity
import app.tether.phone.widget.SmallKind
import app.tether.phone.widget.SmallRoom
import app.tether.phone.widget.SmallWidgets
import app.tether.phone.widget.TwoWidget
import app.tether.phone.widget.WidgetButton
import app.tether.phone.widget.WidgetModel
import app.tether.phone.widget.actionIntent
import app.tether.phone.widget.smallViews
import app.tether.phone.widget.widgetOf
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf

/** The widgets for one action and for two. */
@RunWith(RobolectricTestRunner::class)
class SmallWidgetTest {
    @get:Rule val compose = createEmptyComposeRule()

    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private val manager get() = app.getSystemService(AppWidgetManager::class.java)

    private fun place(kind: SmallKind): Int = shadowOf(manager).createWidget(
        kind.provider, if (kind == SmallKind.One) R.layout.widget_one else R.layout.widget_two,
    )

    private fun drawn(
        kind: SmallKind,
        phase: Phase,
        vararg buttons: WidgetButton,
        note: String? = null,
        room: SmallRoom = SmallRoom.Status,
    ): View {
        val model = WidgetModel(true, "My-PC", phase, SampleState, buttons.toList(), ThemeChoice.System, note)
        return smallViews(app, model, kind, 7, room).apply(app, FrameLayout(app))
    }

    private fun texts(view: View): List<String> = when {
        view.visibility != View.VISIBLE -> emptyList()
        view is TextView -> listOf(view.text.toString())
        view is ViewGroup -> (0 until view.childCount).flatMap { texts(view.getChildAt(it)) }
        else -> emptyList()
    }

    /** What a screen reader hears on the widget's first button. */
    private fun said(id: Int): String =
        shadowOf(manager).getViewFor(id).findViewById<View>(R.id.button0).contentDescription.toString()

    private fun settle(until: () -> Boolean) {
        repeat(200) {
            shadowOf(Looper.getMainLooper()).idle()
            if (until()) return
            Thread.sleep(10)
        }
        throw AssertionError("it never happened")
    }

    @Test
    fun every_action_can_be_pressed_on_both_sizes_whatever_the_pc_does() {
        WidgetButton.entries.forEach { button ->
            listOf(Phase.Online, Phase.Off, Phase.NoNetwork).forEach { phase ->
                val one = drawn(SmallKind.One, phase, button)
                assertTrue("$button $phase", one.findViewById<View>(R.id.button0).hasOnClickListeners())
                val two = drawn(SmallKind.Two, phase, WidgetButton.Wake, button)
                assertTrue("$button $phase", two.findViewById<View>(R.id.button1).hasOnClickListeners())
            }
        }
    }

    @Test
    fun at_the_size_of_a_cell_every_button_has_room() {
        SmallKind.entries.forEach { kind ->
            val view = drawn(kind, Phase.Online, WidgetButton.Wake, WidgetButton.Sleep)
            val exactly = { size: Int -> View.MeasureSpec.makeMeasureSpec(size, View.MeasureSpec.EXACTLY) }
            view.measure(exactly(76 * kind.holds), exactly(98))
            view.layout(0, 0, 76 * kind.holds, 98)
            listOf(R.id.button0, R.id.label0, R.id.icon0).forEach { part ->
                val drawnPart = view.findViewById<View>(part)
                assertTrue("$kind $part", drawnPart.width >= 20 && drawnPart.height >= 20)
            }
        }
    }

    @Test
    fun a_pc_out_of_reach_is_said_and_wake_stays_wake() {
        assertEquals(listOf("Lock"), texts(drawn(SmallKind.One, Phase.Online, WidgetButton.Lock)))
        assertEquals(listOf("Can't reach"), texts(drawn(SmallKind.One, Phase.Off, WidgetButton.Lock)))
        assertEquals(listOf("Wake"), texts(drawn(SmallKind.One, Phase.Off, WidgetButton.Wake)))
        assertEquals(listOf("No network"), texts(drawn(SmallKind.One, Phase.NoNetwork, WidgetButton.Wake)))
        assertEquals(
            listOf("Can't reach", "Wake", "Sleep"),
            texts(drawn(SmallKind.Two, Phase.Off, WidgetButton.Wake, WidgetButton.Sleep)),
        )
        assertEquals(
            listOf("My-PC", "Wake", "Sleep"),
            texts(drawn(SmallKind.Two, Phase.Online, WidgetButton.Wake, WidgetButton.Sleep)),
        )
    }

    @Test
    fun a_short_cell_drops_the_line_first_and_then_the_words() {
        val buttons = arrayOf(WidgetButton.Wake, WidgetButton.Sleep)
        assertEquals(listOf("Wake", "Sleep"), texts(drawn(SmallKind.Two, Phase.Off, *buttons, room = SmallRoom.Labels)))
        assertEquals(
            listOf("Can't reach PC", "Sleep"),
            texts(drawn(SmallKind.Two, Phase.Off, *buttons, note = "Can't reach PC", room = SmallRoom.Labels)),
        )
        assertEquals(emptyList<String>(), texts(drawn(SmallKind.Two, Phase.Off, *buttons, room = SmallRoom.Icons)))
    }

    @Test
    fun a_widget_nobody_chose_for_has_a_useful_default() {
        assertEquals(listOf(WidgetButton.Wake), SmallWidgets.buttons(app, place(SmallKind.One), SmallKind.One))
        assertEquals(
            listOf(WidgetButton.Wake, WidgetButton.Sleep),
            SmallWidgets.buttons(app, place(SmallKind.Two), SmallKind.Two),
        )
    }

    @Test
    fun copies_hold_their_own_actions_until_they_are_taken_off() {
        val first = place(SmallKind.One)
        val second = place(SmallKind.One)
        val pair = place(SmallKind.Two)
        SmallWidgets.choose(app, first, listOf(WidgetButton.Lock))
        SmallWidgets.choose(app, second, listOf(WidgetButton.TvMode, WidgetButton.Mute))
        SmallWidgets.choose(app, pair, listOf(WidgetButton.Restart, WidgetButton.ShutDown))
        assertEquals(
            setOf(
                listOf(WidgetButton.Lock),
                // A 1×1 holds one.
                listOf(WidgetButton.TvMode),
                listOf(WidgetButton.Restart, WidgetButton.ShutDown),
            ),
            SmallWidgets.placed(app).map { it.buttons }.toSet(),
        )
        assertEquals("Lock, Pair", said(first))
        OneWidget().onDeleted(app, intArrayOf(first))
        TwoWidget().onDeleted(app, intArrayOf(pair))
        assertEquals(setOf(second), app.settings.prefs.value.smallWidgets.keys)
    }

    @Test
    fun a_press_is_answered_on_the_widget_that_was_pressed() {
        val pressed = place(SmallKind.One)
        val other = place(SmallKind.One)
        SmallWidgets.updateAll(app)
        val before = said(other)
        app.sendBroadcast(actionIntent(app, WidgetButton.Sleep, pressed))
        // Nothing is paired here, so that is what the press comes to.
        settle { said(pressed) == "Sleep, Pair first" || said(pressed) == "Wake, Pair first" }
        assertEquals(before, said(other))
    }

    /** The whole way of a tap. Tailscale is not on here, so no laptop is reached. */
    @Test
    fun wake_away_from_home_goes_to_the_other_computer() {
        app.store.savePaired("""{"pc":"ab","name":"My-PC","addresses":["192.168.77.10"]}""")
        val id = place(SmallKind.One)
        SmallWidgets.updateAll(app)
        app.sendBroadcast(actionIntent(app, WidgetButton.Wake, id))
        settle { said(id) == "Wake, Wake: home only" }
        app.store.saveWakeHelper("100.101.102.103")
        app.sendBroadcast(actionIntent(app, WidgetButton.Wake, id))
        settle { said(id) == "Wake, No answer" }
    }

    @Test
    fun two_widgets_with_the_same_action_do_not_share_a_press() {
        val a = actionIntent(app, WidgetButton.Sleep, 1)
        val b = actionIntent(app, WidgetButton.Sleep, 2)
        assertTrue(!a.filterEquals(b))
        assertEquals(1, widgetOf(a))
        assertNotEquals(widgetOf(a), widgetOf(b))
        assertEquals(null, widgetOf(actionIntent(app, WidgetButton.Sleep)))
    }

    @Test
    fun shut_down_still_asks_first_from_a_small_widget() {
        val id = place(SmallKind.One)
        SmallWidgets.choose(app, id, listOf(WidgetButton.ShutDown))
        val model = WidgetModel(true, "My-PC", Phase.Online, SampleState, listOf(WidgetButton.ShutDown), ThemeChoice.System)
        val view = smallViews(app, model, SmallKind.One, id, SmallRoom.Labels).apply(app, FrameLayout(app))
        view.findViewById<View>(R.id.button0).performClick()
        shadowOf(Looper.getMainLooper()).idle()
        val asked = shadowOf(app).nextStartedActivity
        assertEquals(ConfirmActivity::class.java.name, asked.component!!.className)
        assertEquals(WidgetButton.ShutDown.name, asked.getStringExtra(EXTRA_BUTTON))
        assertEquals(id, widgetOf(asked))
    }

    private fun pick(id: Int) = Robolectric.buildActivity(
        PickActivity::class.java,
        Intent(app, PickActivity::class.java).putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, id),
    )

    @Test
    fun the_choosing_screen_does_nothing_for_a_widget_that_is_not_tethers() {
        val controller = pick(999).create()
        assertTrue(controller.get().isFinishing)
        assertEquals(android.app.Activity.RESULT_CANCELED, shadowOf(controller.get()).resultCode)
        assertEquals(emptyMap<Int, List<WidgetButton>>(), app.settings.prefs.value.smallWidgets)
    }

    @Test
    fun a_new_two_takes_the_two_that_were_tapped() {
        val id = place(SmallKind.Two)
        val controller = pick(id).setup()
        compose.onNodeWithTag("pick Lock").performScrollTo().performClick()
        compose.onNodeWithText("It holds two.", substring = true).assertExists()
        compose.onNodeWithTag("pick Sleep").performScrollTo().performClick()
        compose.onNodeWithTag("pick Lock").performScrollTo().performClick()
        compose.onNodeWithText("Save").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(listOf(WidgetButton.Wake, WidgetButton.Lock), app.settings.prefs.value.smallWidgets[id])
        assertEquals(android.app.Activity.RESULT_OK, shadowOf(controller.get()).resultCode)
    }

    @Test
    fun settings_adds_one_with_its_action_and_changes_one_that_is_there() {
        var placed by mutableStateOf(listOf(PlacedSmall(5, SmallKind.One, listOf(WidgetButton.Wake))))
        val added = mutableListOf<Pair<SmallKind, List<WidgetButton>>>()
        val screen = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
        screen.setContent {
            TetherTheme(dark = true) {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    SmallWidgetTile(
                        placed,
                        add = { kind, chosen -> added.add(kind to chosen); false },
                        change = { id, chosen -> placed = listOf(PlacedSmall(id, SmallKind.One, chosen)) },
                    )
                }
            }
        }
        compose.onNodeWithText("Add 2×1").performScrollTo().performClick()
        compose.onNodeWithText("Add").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(listOf(SmallKind.Two to SmallKind.Two.default), added)
        // Android would not ask, so the way by hand shows.
        compose.onNodeWithText("No box?", substring = true).assertExists()
        compose.onNodeWithTag("change 5").performScrollTo().performClick()
        compose.onNodeWithTag("pick Lock").performScrollTo().performClick()
        compose.onNodeWithText("Save").performScrollTo().performClick()
        compose.waitForIdle()
        compose.onNodeWithText("1×1 · Lock").assertExists()
    }

    @Test
    fun one_asked_for_inside_the_app_is_given_its_action_when_it_arrives() {
        shadowOf(manager).setRequestPinAppWidgetSupported(false)
        assertTrue(!SmallWidgets.request(app, SmallKind.Two, listOf(WidgetButton.Lock)))
        shadowOf(manager).setRequestPinAppWidgetSupported(true)
        assertTrue(SmallWidgets.request(app, SmallKind.One, listOf(WidgetButton.TvMode)))
        // What Android sends back: the choice, with the new widget's id added.
        val id = place(SmallKind.One)
        PinnedReceiver().onReceive(
            app,
            Intent().putExtra(EXTRA_CHOSEN, "TvMode").putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, id),
        )
        assertEquals(listOf(WidgetButton.TvMode), app.settings.prefs.value.smallWidgets[id])
    }
}
