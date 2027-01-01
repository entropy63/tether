package app.tether.phone

import app.tether.phone.link.Answer
import app.tether.phone.link.GpuStats
import app.tether.phone.link.LinkCode
import app.tether.phone.link.PcStats
import app.tether.phone.link.Usage
import app.tether.phone.ui.stats.Gauge
import app.tether.phone.ui.stats.HeatLevel
import app.tether.phone.ui.stats.HeatWatch
import app.tether.phone.ui.stats.Levels
import app.tether.phone.ui.stats.Line
import app.tether.phone.ui.stats.Part
import app.tether.phone.ui.stats.StatsHistory
import app.tether.phone.ui.stats.StatsModel
import app.tether.phone.ui.stats.gauges
import app.tether.phone.ui.stats.networkTop
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** The minute behind the graphs, and when a part is hot. */
class StatsHistoryTest {
    private val history = StatsHistory()

    private fun load(now: Long, percent: Int?) = history.add(now, PcStats(cpuPercent = percent))

    /** The pieces of a line as (seconds before now, value). */
    private fun pieces(line: Line): List<List<Pair<Double, Float>>> {
        val pieces = mutableListOf<MutableList<Pair<Double, Float>>>()
        fun ago(x: Float) = Math.round((1 - x) * 600) / 10.0
        history.walk(line, { x, v -> pieces += mutableListOf(ago(x) to v) }, { x, v -> pieces.last() += ago(x) to v })
        return pieces
    }

    @Test
    fun readings_lie_where_their_time_was_not_side_by_side() {
        load(100_000, 10)
        load(101_000, 20)
        load(105_000, 30)
        assertEquals(listOf(listOf(5.0 to 10f, 4.0 to 20f, 0.0 to 30f)), pieces(history.processor))
        assertEquals(30f, history.processor.most)
    }

    @Test
    fun only_the_last_minute_is_kept_and_the_line_comes_in_from_the_edge() {
        load(0, 90)
        for (at in 1..5) load(at * 1000L, 10)
        for (at in 6..70) load(at * 1000L, 50)
        val line = pieces(history.processor).single()
        assertEquals(60.0 to 50f, line.first())
        assertEquals(0.0 to 50f, line.last())
        assertEquals("what is out of sight counts no more", 50f, history.processor.most)
        load(131_000, 60)
        assertEquals("all of them were too old", 1, history.size)
    }

    @Test
    fun the_way_across_the_left_edge_is_measured() {
        load(0, 0)
        load(4_000, 100)
        for (at in 5..61) load(at * 1000L, 100)
        assertEquals(60.0 to 25f, pieces(history.processor).single().first())
    }

    @Test
    fun however_many_come_the_room_stays_the_same_and_the_newest_are_kept() {
        for (i in 0 until 5_000) load(i * 100L, i % 100)
        assertEquals(128, history.size)
        assertEquals(0.0 to 99f, pieces(history.processor).single().last())
    }

    @Test
    fun a_pause_a_long_wait_and_a_missing_value_are_gaps() {
        load(1_000, 10)
        load(2_000, 20)
        history.pause()
        load(4_000, 30)
        load(5_000, null)
        load(6_000, 0)
        load(7_000, 5)
        // Nobody knows what was in these eight seconds.
        load(15_000, 40)
        assertEquals(
            listOf(listOf(14.0 to 10f, 13.0 to 20f), listOf(11.0 to 30f), listOf(9.0 to 0f, 8.0 to 5f), listOf(0.0 to 40f)),
            pieces(history.processor),
        )
    }

    @Test
    fun what_the_pc_never_told_has_no_line() {
        load(1_000, 10)
        assertNull(history.processorHeat.most)
        assertEquals(emptyList<Any>(), pieces(history.processorHeat))
        assertEquals(emptyList<Any>(), history.cards)
        assertEquals(emptyList<Any>(), StatsHistory().run { cards })
    }

    @Test
    fun every_graphics_card_has_its_own_line_wherever_it_is_in_the_list() {
        val big = GpuStats("Big", 80, 60)
        val small = GpuStats("Small", 5)
        history.add(1_000, PcStats(gpus = listOf(big, small)))
        val (first, second) = history.cards
        history.add(2_000, PcStats(gpus = listOf(small, big)))
        assertSame(second, history.cards[0])
        assertSame(first, history.cards[1])
        assertEquals(listOf(listOf(1.0 to 80f, 0.0 to 80f)), pieces(first.load))
        assertNull(second.heat.most)
        // One is left out for a moment: a gap, and it goes on.
        history.add(3_000, PcStats(gpus = listOf(big)))
        history.add(4_000, PcStats(gpus = listOf(big, small)))
        assertEquals(listOf(listOf(3.0 to 5f, 2.0 to 5f), listOf(0.0 to 5f)), pieces(second.load))
        // Two of the same name are two.
        history.add(5_000, PcStats(gpus = listOf(big, big.copy(percent = 3))))
        assertEquals(listOf(0.0 to 3f), pieces(history.cards[1].load).single())
        // The one card of an older PC.
        history.add(6_000, PcStats(gpuName = "RTX", gpuPercent = 41))
        assertEquals(41f, history.cards.single().load.most)
    }

    @Test
    fun hot_takes_three_readings_in_a_row_and_three_degrees_back() {
        fun levels(watch: HeatWatch, vararg celsius: Int?) = celsius.map {
            watch.add(it)
            watch.level
        }
        val (n, h, v) = HeatLevel.entries
        assertEquals(listOf(n, n, n, n, n, h), levels(HeatWatch.processor(), 85, 85, 84, 85, 86, 85))
        assertEquals(listOf(n, n, h, h, h, n, n, n, h), levels(HeatWatch.processor(), 90, 90, 90, 84, 83, 82, 85, 85, 85))
        assertEquals(listOf(n, n, v, v, v, h, h), levels(HeatWatch.processor(), 95, 99, 95, 94, 93, 92, 94))
        assertEquals("three of them hot, not three very hot", listOf(n, n, h, h, v), levels(HeatWatch.processor(), 94, 95, 95, 94, 95).dropLast(1) + levels(HeatWatch.processor(), 95, 95, 95).last())
        assertEquals("far down at once", listOf(n, n, v, n), levels(HeatWatch.processor(), 96, 96, 96, 60))
        assertEquals(listOf(n, n, h, h, n), levels(HeatWatch.graphics(), 83, 83, 83, 81, 80))
        assertEquals(listOf(n, n, v, h), levels(HeatWatch.graphics(), 92, 92, 92, 89))
        assertEquals("left out once it stays", listOf(n, n, h, h, h, h, n), levels(HeatWatch.processor(), 88, 88, 88, null, null, 88, 60))
        assertEquals("gone it is not", listOf(n, n, h, h, h, n), levels(HeatWatch.processor(), 88, 88, 88, null, null, null))
        assertEquals("a gap is not in a row", listOf(n, n, n, n, n, h), levels(HeatWatch.processor(), 88, 88, null, 88, 88, 88))
    }

    @Test
    fun after_a_pause_hot_is_counted_anew() {
        repeat(3) { history.add(1_000L * it, PcStats(cpuCelsius = 96, gpus = listOf(GpuStats("Big", 80, 84)))) }
        assertEquals(HeatLevel.VeryHot, history.processorWatch.level)
        assertEquals(HeatLevel.Hot, history.cards[0].watch.level)
        history.pause()
        history.add(9_000, PcStats(cpuCelsius = 96, gpus = listOf(GpuStats("Big", 80, 84))))
        assertEquals(HeatLevel.Normal, history.processorWatch.level)
        assertEquals(HeatLevel.Normal, history.cards[0].watch.level)
    }

    @Test
    fun a_hot_part_says_so_in_words_and_its_temperature_once() {
        val gb = 1L shl 30
        val stats = PcStats(
            cpuPercent = 97, cpuMhz = 4900, cpuCelsius = 96,
            gpus = listOf(GpuStats("Big", 88, 84, Usage(11 * gb, 12 * gb)), GpuStats("Small", 1)),
        )
        val levels = Levels(HeatLevel.VeryHot, listOf(HeatLevel.Hot, HeatLevel.Normal))
        assertEquals(
            listOf(
                Gauge(Part.Processor, "Processor", 97, "4.9 GHz", null, "Very hot, 96 °C", HeatLevel.VeryHot),
                Gauge(Part.Graphics, "Graphics 1", 88, "Memory 11 of 12 GB", "Big", "Hot, 84 °C", HeatLevel.Hot),
                Gauge(Part.Graphics, "Graphics 2", 1, "Temperature not available · memory not available", "Small"),
            ),
            gauges(stats, levels),
        )
        assertEquals("Very hot", gauges(stats.copy(cpuCelsius = null), levels)[0].badge)
        assertEquals("4.9 GHz · 96 °C", gauges(stats)[0].detail)
    }

    @Test
    fun the_network_goes_to_one_megabyte_at_least_and_grows_in_steps() {
        val mb = 1L shl 20
        assertEquals(mb, networkTop(0f))
        assertEquals(mb, networkTop(3_000f))
        assertEquals(2 * mb, networkTop(1.1f * mb))
        assertEquals(5 * mb, networkTop(2.2f * mb))
        assertEquals(100 * mb, networkTop(100f * mb))
        assertEquals(200 * mb, networkTop(101f * mb))
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun the_model_keeps_the_minute_over_a_pause_with_a_gap_and_marks_a_failure() = runTest {
        var answer: Answer<PcStats> = Answer.Ok(PcStats(cpuPercent = 20))
        val model = StatsModel({ delay(400); answer }, { 0 }, { testScheduler.currentTime })
        val kept = model.ui.history
        val first = launch { model.live() }
        advanceTimeBy(10_100)
        first.cancel()
        advanceTimeBy(1_500)
        assertEquals(10, kept.size)
        val again = launch { model.live() }
        advanceTimeBy(3_000)
        answer = Answer.Error(LinkCode.Failed)
        advanceTimeBy(1_000)
        answer = Answer.Ok(PcStats(cpuPercent = 21))
        advanceTimeBy(4_000)
        again.cancel()
        assertSame(kept, model.ui.history)
        var starts = 0
        kept.walk(kept.processor, { _, _ -> starts++ }, { _, _ -> })
        assertEquals("a pause of a second and a failure", 3, starts)
        assertTrue(kept.size in 14..17)
    }
}
