package app.tether.phone

import android.content.Context
import app.tether.phone.input.PadSettings
import app.tether.phone.input.TouchpadPrefs
import app.tether.phone.ui.keys.PadLayout
import app.tether.phone.ui.keys.PadRow
import app.tether.phone.ui.keys.PadRow.Clicks
import app.tether.phone.ui.keys.PadRow.Keyboard
import app.tether.phone.ui.keys.PadRow.Keys
import app.tether.phone.ui.keys.PadRow.Modifiers
import app.tether.phone.ui.keys.PadRow.Pad
import app.tether.phone.ui.keys.Strip
import app.tether.phone.ui.keys.landing
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

@RunWith(RobolectricTestRunner::class)
class PadLayoutTest {
    private val usual = PadLayout()
    private val all = listOf(Pad, Clicks, Modifiers, Keys, Keyboard)

    @Test
    fun unchanged_it_is_the_design_of_before() {
        // 10 + 56 + 10 + 50 + 8 + 46 + 10 + 56
        assertEquals(246f, usual.under(all), 0f)
        val fitted = usual.fit(700f)
        assertEquals(all, fitted.rows)
        assertEquals(330f, fitted.pad, 0f)
        assertEquals(listOf(Keyboard, Modifiers, Keys, Clicks), usual.side())
    }

    @Test
    fun the_area_shrinks_before_a_row_goes() {
        assertEquals(96f, usual.copy(padHeight = 500).fit(246f + 96f).pad, 0f)
        assertEquals(500f, usual.copy(padHeight = 500).fit(900f).pad, 0f)
    }

    @Test
    fun for_a_picture_the_area_shrinks_further_before_a_row_goes() {
        val fitted = usual.fit(246f + 56f, PadLayout.SMALLEST)
        assertEquals(all, fitted.rows)
        assertEquals(56f, fitted.pad, 0f)
        assertEquals(all - Clicks, usual.fit(246f + 55f, PadLayout.SMALLEST).rows)
    }

    @Test
    fun rows_go_in_the_order_of_before_and_the_keyboard_stays() {
        assertEquals(all - Clicks, usual.fit(300f).rows)
        assertEquals(listOf(Pad, Modifiers, Keyboard), usual.fit(230f).rows)
        assertEquals(listOf(Pad, Keyboard), usual.fit(150f).rows)
        // Hidden by the person: not brought back.
        assertEquals(listOf(Pad, Keys), usual.copy(hidden = setOf(Keyboard, Modifiers)).fit(130f).rows)
    }

    @Test
    fun a_row_goes_exactly_where_it_did_before() {
        assertEquals(all - Clicks, usual.fit(236f).rows)
        assertEquals(56f, usual.fit(236f).pad, 0f)
        assertEquals(listOf(Pad, Modifiers, Keyboard), usual.fit(235f).rows)
        assertEquals(listOf(Pad, Modifiers, Keyboard), usual.fit(182f).rows)
        assertEquals(56f, usual.fit(182f).pad, 0f)
        assertEquals(listOf(Pad, Keyboard), usual.fit(181f).rows)
    }

    @Test
    fun with_no_room_at_all_the_area_is_nothing_and_not_less() {
        for (room in listOf(0f, -40f)) {
            assertEquals(listOf(Pad, Keyboard), usual.fit(room).rows)
            assertEquals(0f, usual.fit(room).pad, 0f)
        }
    }

    @Test
    fun while_typing_the_button_is_a_key_in_the_last_row_of_keys() {
        assertEquals(listOf(Pad, Clicks, Modifiers, Keys), usual.shown(typing = true))
        // 10 + 56 + 10 + 50 + 8 + 46
        assertEquals(180f, usual.under(usual.shown(true), true), 0f)
        assertEquals(Keys, usual.carrier(usual.shown(true)))
        // Beside the area the rows scroll: there it is first, where nothing cuts it off.
        assertEquals(listOf(Keys, Modifiers, Clicks), usual.side(typing = true))
        assertEquals(listOf(Keyboard, Modifiers, Keys, Clicks), usual.side(typing = false))
        assertEquals(Modifiers, usual.copy(hidden = setOf(Keys)).let { it.carrier(it.shown(true)) })
        assertEquals(Clicks, usual.copy(hidden = setOf(Keys, Modifiers)).let { it.carrier(it.shown(true)) })
        // The nearest to the phone's keyboard, however they stand.
        val mine = PadLayout(listOf(Keyboard, Keys, Pad, Modifiers, Clicks))
        assertEquals(listOf(Keys, Pad, Modifiers, Clicks), mine.shown(true))
        assertEquals(Modifiers, mine.carrier(mine.shown(true)))
        assertEquals(listOf(Modifiers, Keys, Clicks), mine.side(typing = true))
    }

    @Test
    fun with_no_row_to_carry_it_the_button_stays_a_lower_bar() {
        val alone = usual.copy(hidden = setOf(Keys, Modifiers, Clicks))
        assertEquals(listOf(Pad, Keyboard), alone.shown(true))
        assertEquals(null, alone.carrier(alone.shown(true)))
        assertEquals(10f + 40f, alone.under(alone.shown(true), true), 0f)
        assertEquals(10f + 56f, alone.under(alone.shown(false)), 0f)
        assertEquals(listOf(Pad, Keyboard), alone.fit(300f, typing = true).rows)
        assertEquals(250f, alone.fit(300f, typing = true).pad, 0f)
        assertEquals(listOf(Keyboard), alone.side(typing = true))
    }

    /**
     * An S23 Ultra: 384 dp wide and 824 high. Without 30 above, a keyboard of 330 and the page's own
     * 14 dp it has 450, of which a picture as wide as the phone takes 216 + 10.
     */
    @Test
    fun while_typing_the_picture_is_first_then_the_area_and_the_click_buttons_are_last() {
        val beside = usual.first(typing = true)
        assertEquals(listOf(Pad, Modifiers, Keys), beside)
        assertEquals(114f, usual.under(beside, true), 0f)

        fun left(room: Float) = usual.fit(room, PadLayout.LEAST_HEIGHT.toFloat(), typing = true)
        assertEquals(beside, left(450f - 226).rows)
        assertEquals(110f, left(450f - 226).pad, 0f)
        // With a lower keyboard the area grows, past its 160 dp too, until the click buttons leave it those.
        assertEquals(beside, left(339f).rows)
        assertEquals(225f, left(339f).pad, 0f)
        assertEquals(listOf(Pad, Clicks, Modifiers, Keys), left(340f).rows)
        assertEquals(160f, left(340f).pad, 0f)
        assertEquals(330f, left(600f).pad, 0f)
        // Without the picture all of it is the area's.
        val without = usual.fit(450f, typing = true)
        assertEquals(listOf(Pad, Clicks, Modifiers, Keys), without.rows)
        assertEquals(270f, without.pad, 0f)
    }

    @Test
    fun the_row_with_the_key_that_hides_the_keyboard_never_goes() {
        for (room in listOf(170f, 169f, 100f, 0f, -40f)) {
            val fitted = usual.fit(room, typing = true)
            assertEquals("$room", if (room == 170f) listOf(Pad, Modifiers, Keys) else listOf(Pad, Modifiers), fitted.rows)
            assertEquals(Modifiers, usual.carrier(listOf(Pad, Modifiers)))
            assertTrue(fitted.pad >= 0f)
        }
        val clicks = usual.copy(hidden = setOf(Keys, Modifiers))
        assertEquals(listOf(Pad, Clicks), clicks.first(true))
        assertEquals(listOf(Pad, Clicks), clicks.fit(100f, 160f, typing = true).rows)
        assertEquals(listOf(Pad, Keys), usual.copy(hidden = setOf(Modifiers)).fit(60f, typing = true).rows)
    }

    @Test
    fun the_area_can_be_alone() {
        val alone = usual.copy(hidden = setOf(Clicks, Modifiers, Keys, Keyboard))
        assertEquals(0f, alone.under(alone.visible), 0f)
        assertEquals(emptyList<Any>(), alone.side())
        assertEquals(700, alone.most(700f))
        for ((room, pad) in listOf(700f to 330f, 100f to 100f, 40f to 40f)) {
            assertEquals(listOf(Pad), alone.fit(room).rows)
            assertEquals(pad, alone.fit(room).pad, 0f)
        }
    }

    @Test
    fun hidden_rows_leave_their_room_and_a_saved_order_holds_everywhere() {
        val mine = PadLayout(listOf(Keyboard, Pad, Modifiers, Clicks, Keys), setOf(Keys))
        assertEquals(listOf(Keyboard, Pad, Modifiers, Clicks), mine.fit(900f).rows)
        assertEquals(listOf(Keyboard, Modifiers, Clicks), mine.side())
        assertEquals(56f + 50f + 56f + 30f, mine.under(mine.visible), 0f)
    }

    @Test
    fun the_area_can_grow_into_what_the_others_leave() {
        assertEquals(454, usual.most(700f))
        // Never less than the least, however small the window.
        assertEquals(PadLayout.LEAST_HEIGHT, usual.most(100f))
    }

    @Test
    fun rows_move_one_place_and_not_past_the_ends() {
        assertEquals(listOf(Clicks, Pad, Modifiers, Keys, Keyboard), usual.moved(Pad, 1).order)
        assertEquals(usual, usual.moved(Pad, -1))
        assertEquals(usual, usual.moved(Keyboard, 1))
    }

    @Test
    fun a_dragged_row_lands_past_the_middle_of_its_neighbour_however_high_it_is_itself() {
        val high = { row: PadRow -> if (row == Pad) 330f else 56f }
        fun to(row: PadRow, by: Float) = landing(PadRow.entries, row, by, 10f, high)
        assertEquals(0, to(Pad, 0f))
        assertEquals(0, to(Pad, 27f))
        assertEquals(1, to(Pad, 29f))
        assertEquals(4, to(Pad, 900f))
        assertEquals(1, to(Clicks, -170f))
        assertEquals(0, to(Clicks, -176f))
        assertEquals(4, to(Keyboard, 50f))
    }

    @Test
    fun what_is_unknown_double_or_missing_is_put_right() {
        val odd = PadLayout.of("keys,gamepad,keys,pad", "pad,clicks,moon", 9_000, "top")
        // The missing ones come after the row they usually follow.
        assertEquals(listOf(Keys, Keyboard, Pad, Clicks, Modifiers), odd.order)
        assertEquals(setOf(Clicks), odd.hidden)
        assertEquals(2_000, odd.padHeight)
        assertEquals(Strip.Right, odd.strip)
        assertEquals(160, PadLayout.of(null, null, 3, null).padHeight)
        assertEquals(usual, PadLayout.of(null, null, null, null))
        assertEquals(odd, PadLayout.decode(odd.encode()))
        assertEquals(usual, PadLayout.decode(usual.encode()))
    }

    @Test
    fun an_order_without_the_area_gets_it_at_the_top() {
        assertEquals(listOf(Pad, Keys, Keyboard, Clicks, Modifiers), PadLayout.of("keys,clicks", null, null, null).order)
    }

    @Test
    fun choices_are_kept() {
        val context = RuntimeEnvironment.getApplication()
        assertEquals(PadSettings(), TouchpadPrefs(context).read())
        val mine = PadSettings(PadLayout(all.reversed(), setOf(Keys), 420, Strip.Left), 130, true)
        TouchpadPrefs(context).save(mine)
        assertEquals(mine, TouchpadPrefs(context).read())
        TouchpadPrefs(context).save(PadSettings())
        assertEquals(PadSettings(), TouchpadPrefs(context).read())
    }

    @Test
    fun a_damaged_store_reads_as_the_defaults() {
        val context = RuntimeEnvironment.getApplication()
        context.getSharedPreferences("touchpad", Context.MODE_PRIVATE).edit()
            .putInt("order", 4).putString("pad_height", "tall").putString("sensitivity", "x").putInt("smooth", 1)
            .putBoolean("strip", true).putStringSet("hidden", setOf("keys")).commit()
        assertEquals(PadSettings(), TouchpadPrefs(context).read())
        context.getSharedPreferences("touchpad", Context.MODE_PRIVATE).edit().clear().putInt("sensitivity", 999).commit()
        assertEquals(400, TouchpadPrefs(context).read().sensitivity)
        for (kept in listOf(50, 100, 130, 200, 210, 400)) {
            TouchpadPrefs(context).save(PadSettings(sensitivity = kept))
            assertEquals(kept, TouchpadPrefs(context).read().sensitivity)
        }
        context.getSharedPreferences("touchpad", Context.MODE_PRIVATE).edit().putInt("sensitivity", 20).commit()
        assertEquals(50, TouchpadPrefs(context).read().sensitivity)
    }
}
