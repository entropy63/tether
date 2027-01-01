package app.tether.phone

import android.content.Context
import app.tether.phone.data.Settings
import app.tether.phone.ui.home.HomeBox
import app.tether.phone.ui.home.HomeBox.Apps
import app.tether.phone.ui.home.HomeBox.Downloads
import app.tether.phone.ui.home.HomeBox.Gamepad
import app.tether.phone.ui.home.HomeBox.Lights
import app.tether.phone.ui.home.HomeBox.Output
import app.tether.phone.ui.home.HomeBox.PhoneSound
import app.tether.phone.ui.home.HomeBox.Power
import app.tether.phone.ui.home.HomeBox.Projection
import app.tether.phone.ui.home.HomeBox.Sound
import app.tether.phone.ui.home.HomeBox.Timer
import app.tether.phone.ui.home.HomeBox.TvMode
import app.tether.phone.ui.home.HomeLayout
import app.tether.phone.ui.home.HomeLayout.Companion.ONE
import app.tether.phone.ui.home.HomeLayout.Companion.TWO
import app.tether.phone.ui.home.HomeLayouts
import app.tether.phone.ui.home.HomeRow
import app.tether.phone.ui.home.Place
import app.tether.phone.ui.home.Placed
import app.tether.phone.ui.home.Room
import app.tether.phone.ui.home.Sight
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** How Home is arranged, as plain data. */
@RunWith(RobolectricTestRunner::class)
class HomeLayoutTest {
    private val all = Sight()
    private fun without(vararg boxes: HomeBox) = Sight(HomeBox.entries.toSet() - boxes.toSet())
    private fun whole(box: HomeBox) = HomeRow(listOf(box), whole = true)
    private fun half(box: HomeBox) = HomeRow(listOf(box), whole = false)
    private fun pair(a: HomeBox, b: HomeBox) = HomeRow(listOf(a, b), whole = false)
    private fun of(vararg placed: Placed) = HomeLayout(listOf(placed.toList()))
    private fun HomeLayout.order() = columns.map { of -> of.map { it.box } }

    @Test
    fun as_it_comes_it_is_the_home_of_before() {
        assertEquals(
            listOf(
                whole(Power), pair(Sound, Output), whole(Projection), pair(Lights, TvMode),
                whole(PhoneSound), whole(Downloads), whole(Timer), pair(Apps, Gamepad),
            ),
            ONE.rows(0, all),
        )
        assertEquals(listOf(whole(Power), whole(Projection), pair(Lights, TvMode), whole(Timer)), TWO.rows(0, all))
        assertEquals(listOf(pair(Sound, Output), whole(PhoneSound), whole(Downloads), pair(Apps, Gamepad)), TWO.rows(1, all))
        for (layout in listOf(ONE, TWO)) assertEquals(HomeBox.entries.toSet(), layout.columns.flatten().map { it.box }.toSet())
        for (layout in listOf(ONE, TWO)) assertEquals(HomeBox.entries.size, layout.columns.flatten().size)
    }

    @Test
    fun what_the_pc_cannot_do_leaves_its_half_to_the_other() {
        assertEquals(whole(Sound), ONE.rows(0, without(Output))[1])
        assertEquals(whole(Lights), ONE.rows(0, without(TvMode))[3])
        assertEquals(whole(TvMode), ONE.rows(0, without(Lights))[3])
        assertEquals(whole(Gamepad), ONE.rows(0, without(Apps)).last())
        assertEquals(whole(PhoneSound), ONE.rows(0, without(Lights, TvMode))[3])
    }

    @Test
    fun a_small_one_alone_keeps_half_a_row() {
        assertEquals(half(Lights), ONE.removed(TvMode).rows(0, all)[3])
        val sizes = of(Placed(Projection), Placed(Power, true), Placed(Timer), Placed(Lights), Placed(TvMode))
        assertEquals(listOf(half(Projection), whole(Power), pair(Timer, Lights), half(TvMode)), sizes.rows(0, all))
        // The two that are left find each other over the one that is not there.
        val gap = of(Placed(Lights), Placed(TvMode), Placed(Timer))
        assertEquals(listOf(pair(Lights, Timer)), gap.rows(0, without(TvMode)))
    }

    @Test
    fun large_words_have_a_row_to_themselves() {
        assertEquals(listOf(whole(Apps), whole(Gamepad)), ONE.rows(0, Sight(large = true)).takeLast(2))
        assertEquals(pair(Lights, TvMode), ONE.rows(0, Sight(large = true))[3])
    }

    @Test
    fun sizes_change_where_they_can() {
        assertEquals(listOf(whole(Sound), half(Output)), ONE.resized(Sound, true).rows(0, all).subList(1, 3))
        assertEquals(ONE, ONE.resized(Lights, true))
        assertEquals(ONE, ONE.resized(Sound, true).resized(Sound, false))
    }

    @Test
    fun removed_and_put_back_where_it_was() {
        val less = ONE.removed(Timer).removed(TvMode)
        assertEquals(listOf(TvMode, Timer), less.away(all))
        assertEquals(listOf(Timer), less.away(without(TvMode)))
        assertEquals(false, Timer in less.seen(0, all))
        assertEquals(ONE, less.putBack(TvMode).putBack(Timer))
        // Also after others were moved meanwhile.
        val moved = less.moved(PhoneSound, -1, all)!!
        assertEquals(listOf(Projection, PhoneSound, Lights, Downloads, Apps, Gamepad), moved.seen(0, all).drop(3))
        assertEquals(Timer, moved.putBack(Timer).seen(0, all).let { it[it.indexOf(Apps) - 1] })
        // Its size too.
        assertEquals(true, ONE.resized(Sound, true).removed(Sound).putBack(Sound).isWide(Sound))
    }

    @Test
    fun everything_can_go_and_come_back() {
        val none = HomeBox.entries.fold(ONE) { it, box -> it.removed(box) }
        assertEquals(emptyList<HomeRow>(), none.rows(0, all))
        assertEquals(ONE, HomeBox.entries.fold(none) { it, box -> it.putBack(box) })
    }

    @Test
    fun one_step_up_or_down_and_not_past_the_ends() {
        assertNull(ONE.moved(Power, -1, all))
        assertNull(ONE.moved(Gamepad, 1, all))
        assertEquals(listOf(Sound, Output, Power), ONE.moved(Power, 1, all)!!.seen(0, all).take(3))
        assertEquals(listOf(Power, Projection, Sound, Output), ONE.moved(Projection, -1, all)!!.seen(0, all).take(4))
        assertEquals(listOf(Power, Output, Sound), ONE.moved(Sound, 1, all)!!.seen(0, all).take(3))
        // Every step can be taken back.
        for (box in HomeBox.entries) ONE.moved(box, 1, all)?.let { assertEquals(box.id, ONE, it.moved(box, -1, all)) }
    }

    @Test
    fun what_is_not_seen_keeps_its_place_when_others_move() {
        val sight = without(Lights, TvMode)
        val moved = ONE.moved(PhoneSound, -1, sight)!!
        assertEquals(listOf(Power, Sound, Output, PhoneSound, Projection, Lights, TvMode, Downloads, Timer, Apps, Gamepad), moved.order()[0])
        assertEquals(ONE.seen(0, sight), moved.moved(PhoneSound, 1, sight)!!.seen(0, sight))
    }

    @Test
    fun across_to_the_other_column() {
        val over = TWO.movedAcross(Projection, all)
        assertEquals(listOf(Power, Lights, TvMode, Timer), over.seen(0, all))
        // Not between the two that share a row.
        assertEquals(listOf(Projection, Sound, Output, PhoneSound, Downloads, Apps, Gamepad), over.seen(1, all))
        val last = TWO.movedAcross(Gamepad, all)
        assertEquals(listOf(Power, Projection, Lights, TvMode, Timer, Gamepad), last.seen(0, all))
        val none = TWO.columns[1].fold(TWO) { it, placed -> it.movedAcross(placed.box, all) }
        assertEquals(emptyList<HomeBox>(), none.seen(1, all))
        assertEquals(listOf(Sound), none.movedAcross(Sound, all).seen(1, all))
    }

    /** 210 wide with a gap of 10: a half is 100. Every box is 50 high. */
    private val room = Room(210f, 10f) { 50f }

    @Test
    fun places_one_under_the_other_and_side_by_side() {
        val places = room.places(ONE, all)
        assertEquals(Place(0f, 0f, 210f, 50f), places[Power])
        assertEquals(Place(0f, 60f, 100f, 50f), places[Sound])
        assertEquals(Place(110f, 60f, 100f, 50f), places[Output])
        val high = Room(210f, 10f) { if (it == Sound) 90f else 50f }.places(ONE, all)
        assertEquals("as high as its neighbour", 90f, high.getValue(Output).height)
        assertEquals(160f, high.getValue(Projection).y)
        val two = Room(430f, 10f) { 50f }.places(TWO, all)
        assertEquals(Place(0f, 0f, 210f, 50f), two[Power])
        assertEquals(Place(330f, 0f, 100f, 50f), two[Output])
    }

    private fun HomeLayout.let(box: HomeBox, x: Float, y: Float, room: Room = this@HomeLayoutTest.room) =
        landed(box, x, y, room, all)

    @Test
    fun let_go_near_its_place_nothing_changes() {
        for (box in HomeBox.entries) {
            val at = room.places(ONE, all).getValue(box)
            assertSame(ONE, ONE.let(box, at.x + 6, at.y + 10))
        }
    }

    @Test
    fun it_lands_at_the_nearest_place() {
        assertEquals(listOf(Sound, Output, Power, Projection), ONE.let(Power, 0f, 55f).seen(0, all).take(4))
        assertEquals("left and right", listOf(Power, Output, Sound), ONE.let(Sound, 100f, 60f).seen(0, all).take(3))
        assertEquals("a small one joins another", listOf(Power, Sound, Output, Projection, TvMode, Lights),
            ONE.let(Lights, 105f, 175f).seen(0, all).take(6))
        assertEquals("far below is the end", Power, ONE.let(Power, 0f, 5_000f).seen(0, all).last())
        assertEquals("far above is the top", Gamepad, ONE.let(Gamepad, 0f, -900f).seen(0, all).first())
    }

    @Test
    fun a_wide_one_never_comes_between_two() {
        for (y in 0..500 step 5) {
            val rows = ONE.let(Timer, 0f, y.toFloat()).rows(0, all)
            for (two in listOf(pair(Sound, Output), pair(Lights, TvMode), pair(Apps, Gamepad))) {
                assertEquals("$y", true, two in rows)
            }
        }
    }

    @Test
    fun the_middle_of_a_box_decides_on_which_side_it_lands() {
        val room = Room(430f, 10f) { 50f }
        assertEquals(1, TWO.let(Power, 120f, 0f, room).columnOf(Power))
        assertEquals(0, TWO.let(Power, 100f, 0f, room).columnOf(Power))
        // Also far below the end of the shorter side, and into an empty one.
        assertEquals(Timer, TWO.let(Timer, 220f, 4_000f, room).seen(1, all).last())
        val empty = TWO.columns[1].fold(TWO) { it, placed -> it.removed(placed.box) }
        assertEquals(listOf(Timer), empty.let(Timer, 220f, 90f, room).seen(1, all))
    }

    @Test
    fun it_is_read_as_it_was_written() {
        val mine = ONE.resized(Sound, true).removed(Timer).moved(Gamepad, -1, all)!!
        assertEquals(mine, HomeLayout.decode(mine.encode(), ONE))
        val two = TWO.movedAcross(Sound, all).removed(Lights)
        assertEquals(two, HomeLayout.decode(two.encode(), TWO))
        val bare = TWO.columns[1].fold(TWO) { it, placed -> it.movedAcross(placed.box, all) }
        assertEquals("one side empty", bare, HomeLayout.decode(bare.encode(), TWO))
    }

    @Test
    fun the_phone_keeps_one_for_each_width() {
        val app = RuntimeEnvironment.getApplication()
        assertEquals(HomeLayouts(), Settings(app).prefs.value.home)
        val one = ONE.resized(Sound, true)
        val two = TWO.removed(Lights)
        Settings(app).setHome(one)
        Settings(app).setHome(two)
        assertEquals(HomeLayouts(one, two), Settings(app).prefs.value.home)
        app.getSharedPreferences("settings", Context.MODE_PRIVATE).edit().putString("home_one", "nonsense").apply()
        assertEquals(HomeLayouts(ONE, two), Settings(app).prefs.value.home)
    }

    @Test
    fun what_makes_no_sense_is_as_it_comes() {
        for (text in listOf(null, "", "|", "hello", "power", "power=wide,,;", "power=wide,sound", "a=b,c=d", "power=wide|sound=small", "{\"a\":1}")) {
            assertEquals("$text", ONE, HomeLayout.decode(text, ONE))
        }
        assertEquals("one column for two", TWO, HomeLayout.decode(ONE.encode(), TWO))
    }

    @Test
    fun a_newer_version_and_an_older_one() {
        val text = ONE.encode()
        assertEquals("not known here", ONE, HomeLayout.decode(text.replace("timer=", "teapot=wide,timer="), ONE))
        assertEquals("a size not known here", ONE, HomeLayout.decode(text.replace("timer=wide", "timer=huge"), ONE))
        assertEquals("twice", ONE, HomeLayout.decode("$text,power=small,-timer=wide", ONE))
        assertEquals("a size it cannot have", ONE, HomeLayout.decode(text.replace("lights=small", "lights=wide"), ONE))
        for (box in HomeBox.entries) {
            val older = text.split(',').filterNot { it.startsWith(box.id + "=") }.joinToString(",")
            assertEquals("${box.id} is new", ONE, HomeLayout.decode(older, ONE))
        }
    }

    /** Arranged by hand in phone 0.14.0, which had no downloads. */
    @Test
    fun a_home_arranged_before_the_downloads_keeps_its_order_and_gets_their_box() {
        val one = "gamepad=small,apps=small,-timer=wide,sound=wide,phone=small,lights=small,power=wide,output=small,tv=small,projection=small"
        val now = HomeLayout.decode(one, ONE)
        assertEquals(one.split(','), now.encode().split(',').filter { !it.startsWith("downloads") })
        assertEquals(true, now.isWide(Downloads))
        // After "Phone sound", but not between the two that share its row.
        assertEquals(listOf(PhoneSound, Lights, Downloads, Power), now.seen(0, all).let { it.drop(it.indexOf(PhoneSound)).take(4) })
        val two = "output=small,sound=small,power=wide,-lights=small|timer=wide,projection=wide,tv=small,apps=small,phone=wide,gamepad=small"
        val wide = HomeLayout.decode(two, TWO)
        assertEquals(two.split('|').map { it.split(',') }, wide.encode().split('|').map { of -> of.split(',').filter { !it.startsWith("downloads") } })
        assertEquals(listOf(PhoneSound, Downloads, Gamepad), wide.seen(1, all).takeLast(3))
    }

    @Test
    fun a_new_box_comes_after_the_one_it_follows_and_not_between_two() {
        val read = HomeLayout.decode("timer=small,-tv=small,lights=small,power=wide", ONE)
        assertEquals(listOf(Timer, Lights), read.rows(0, all).first().boxes)
        // Phone sound follows TV mode, which is away between those two.
        assertEquals(true, read.order()[0].let { it.indexOf(PhoneSound) > it.indexOf(Lights) })
        val pair = HomeLayout.decode(ONE.encode().replace(",phone=wide", "").replace("lights=small,tv=small", "tv=small,lights=small"), ONE)
        assertEquals(listOf(TvMode, Lights, PhoneSound), pair.order()[0].let { it.subList(4, 7) })
    }
}
