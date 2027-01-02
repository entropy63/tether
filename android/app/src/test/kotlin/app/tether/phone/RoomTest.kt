package app.tether.phone

import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import app.tether.phone.ui.Room
import app.tether.phone.ui.RoomKeeper
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The one rule about the size of the window, without a screen. */
class RoomTest {
    private fun room(wide: Int, high: Int, was: Boolean? = null) = Room.of(DpSize(wide.dp, high.dp), was)

    @Test
    fun every_size_of_the_design() {
        fun check(wide: Int, high: Int, rail: Boolean, low: Boolean, two: Boolean) =
            assertEquals("$wide x $high", Room(rail, low, two), room(wide, high))
        // A phone upright: as it always was.
        check(384, 824, rail = false, low = false, two = false)
        check(412, 915, rail = false, low = false, two = false)
        // And lying down: wide enough for two columns of boxes, and low.
        check(824, 384, rail = true, low = true, two = true)
        // 8 inch.
        check(960, 600, rail = true, low = false, two = true)
        check(600, 960, rail = false, low = false, two = false)
        // 4:3.
        check(1024, 768, rail = true, low = false, two = true)
        check(768, 1024, rail = false, low = false, two = true)
        // 12 inch, two guesses, and 14.
        check(1318, 824, rail = true, low = false, two = true)
        check(824, 1318, rail = false, low = false, two = true)
        check(1400, 876, rail = true, low = false, two = true)
        check(1480, 924, rail = true, low = false, two = true)
        // Half of the screen: like the phone.
        check(654, 824, rail = false, low = false, two = false)
        check(694, 876, rail = false, low = false, two = true)
    }

    @Test
    fun nearly_square_the_bar_stays_where_it_was() {
        assertTrue(room(800, 780, was = true).rail)
        assertFalse(room(800, 780, was = false).rail)
        assertTrue(room(780, 800, was = true).rail)
        // Two thirds of a tablet of 14 inch.
        assertFalse(room(930, 876, was = false).rail)
        // The first window goes by its longer side.
        assertTrue(room(800, 780).rail)
        assertFalse(room(780, 800).rail)
        // A tenth longer, and it changes over.
        assertFalse(room(879, 800, was = false).rail)
        assertTrue(room(880, 800, was = false).rail)
        assertTrue(room(800, 879, was = true).rail)
        assertFalse(room(800, 880, was = true).rail)
    }

    /** A phone that shares its screen: beside a bar of 92 dp the page would be narrower than any phone. */
    @Test
    fun a_narrow_window_has_the_bar_below_however_low_it_is() {
        assertFalse(room(412, 330).rail)
        assertFalse(room(479, 300, was = true).rail)
        assertTrue(room(480, 300).rail)
    }

    @Test
    fun two_columns_need_640_dp_beside_the_bar_or_over_it() {
        assertFalse(room(667, 900).two)
        assertTrue(room(668, 900).two)
        assertFalse(room(759, 500).two)
        assertTrue(room(760, 500).two)
    }

    @Test
    fun low_is_less_than_480() {
        assertTrue(room(900, 479).low)
        assertFalse(room(900, 480).low)
    }

    @Test
    fun it_changes_over_only_when_the_size_rests() {
        val keeper = RoomKeeper(DpSize(1318.dp, 824.dp), null)
        fun at(wide: Int) = DpSize(wide.dp, 824.dp)
        // The line between two apps is pulled across and back again.
        for (wide in listOf(1200, 900, 700, 650, 900, 1300)) {
            assertEquals(Room(rail = true, low = false, two = true), keeper.at(at(wide)))
            assertFalse(keeper.atOnce(at(wide)))
        }
        keeper.rests(at(654))
        assertEquals(Room(rail = false, low = false, two = false), keeper.at(at(654)))
        // Wider again: until it rests, the bar is below.
        assertFalse(keeper.at(at(1318)).rail)
        keeper.rests(at(1318))
        assertTrue(keeper.at(at(1318)).rail)
    }

    /** Turned, the size does not pass through others: no moment with the wrong arrangement. */
    @Test
    fun turned_it_changes_at_once() {
        val keeper = RoomKeeper(DpSize(1318.dp, 824.dp), null)
        val upright = DpSize(824.dp, 1318.dp)
        assertTrue(keeper.atOnce(upright))
        assertFalse(keeper.at(upright).rail)
        // Half of the screen, turned with the line between the two apps.
        val half = RoomKeeper(DpSize(654.dp, 824.dp), null)
        assertTrue(half.at(DpSize(824.dp, 640.dp)).rail)
    }

    @Test
    fun what_it_was_is_kept_over_a_nearly_square_size() {
        val keeper = RoomKeeper(DpSize(1318.dp, 824.dp), null)
        keeper.rests(DpSize(800.dp, 780.dp))
        assertTrue(keeper.at(DpSize(800.dp, 780.dp)).rail)
        keeper.rests(DpSize(600.dp, 780.dp))
        keeper.rests(DpSize(800.dp, 780.dp))
        assertFalse(keeper.at(DpSize(800.dp, 780.dp)).rail)
        // The app was ended meanwhile, and comes back to the same window.
        assertTrue(RoomKeeper(DpSize(780.dp, 800.dp), was = true).at(DpSize(780.dp, 800.dp)).rail)
    }
}
