package app.tether.phone

import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.unit.Density
import app.tether.phone.link.DiskStats
import app.tether.phone.link.GpuStats
import app.tether.phone.link.PcStats
import app.tether.phone.link.Usage
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.stats.StatsHistory
import app.tether.phone.ui.stats.StatsScreen
import app.tether.phone.ui.stats.StatsUi
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LightColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import java.util.Locale
import java.util.TimeZone
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Pretend PCs, and a minute of each. */
object SampleRigs {
    private const val GB = 1L shl 30
    private const val MB = 1L shl 20

    private val system = DiskStats("C:", Usage(305 * GB, 500 * GB), 7, 1_200_000, 40_000)
    private val games = DiskStats("D:", Usage(1700 * GB, 1863 * GB), 0, 0, 0)

    val calm = PcStats(
        cpuPercent = 12, cpuMhz = 3800, cpuCelsius = 46, memory = Usage(12 * GB, 32 * GB),
        gpus = listOf(GpuStats("NVIDIA GeForce RTX 4070", 41, 58, Usage(3 * GB, 12 * GB))),
        disks = listOf(system, games), netDown = 2_200_000, netUp = 300_000, uptimeSecs = 5 * 3600 + 12 * 60,
    )
    val hot = calm.copy(
        cpuPercent = 97, cpuMhz = 4900, cpuCelsius = 96, memory = Usage(41 * GB / 2, 32 * GB),
        gpus = listOf(GpuStats("NVIDIA GeForce RTX 4070", 88, 84, Usage(11 * GB, 12 * GB))),
    )
    /** Two cards, one of them silent about most, no temperature of the processor, and six drives. */
    val much = calm.copy(
        cpuCelsius = null, gpus = calm.gpus + GpuStats("Intel UHD Graphics 770", 2),
        disks = listOf(system, games, DiskStats("E:")) + ('F'..'H').map { games.copy(name = "$it:") },
        netDown = 48 * MB,
    )
    /** No graphics card, no temperature, one drive. */
    val little = calm.copy(cpuCelsius = null, gpus = emptyList(), disks = listOf(system))

    private fun wave(second: Int, now: Double, swing: Double) =
        now + swing * (Math.sin(second * 0.9) * 0.4 + Math.sin(second * 0.37 + 2) * 0.6) * minOf(1.0, (59 - second) / 6.0)

    private fun Int.waved(second: Int, swing: Double, most: Double = 100.0) =
        wave(second, toDouble(), swing).coerceIn(0.0, most).toInt()

    /** The whole minute that ends with this. [rises]: it was calm before. [without]: seconds the PC was not read. */
    fun minute(stats: PcStats, rises: Boolean = false, without: IntRange = IntRange.EMPTY) = StatsHistory().apply {
        for (second in -1..59) {
            if (second in without) {
                pause()
                continue
            }
            val part = if (rises) ((second - 18) / 8.0).coerceIn(0.25, 1.0) else 1.0
            add(
                second * 1000L + 1000,
                if (second == 59) stats else stats.copy(
                    cpuPercent = stats.cpuPercent?.let { (it.waved(second, 9.0) * part).toInt() },
                    cpuCelsius = stats.cpuCelsius?.waved(second, 2.0),
                    memory = stats.memory?.let { it.copy(used = wave(second, it.used.toDouble(), GB * 0.2).toLong()) },
                    gpus = stats.gpus.map { card ->
                        card.copy(
                            percent = card.percent?.let { (it.waved(second + 9, 14.0) * part).toInt() },
                            celsius = card.celsius?.waved(second + 9, 2.0),
                        )
                    },
                    netDown = stats.netDown?.let { wave(second, it.toDouble(), it * 0.8).coerceAtLeast(0.0).toLong() },
                    netUp = stats.netUp?.let { wave(second + 5, it.toDouble(), it * 0.6).coerceAtLeast(0.0).toLong() },
                ),
            )
        }
    }
}

/** Pictures of Stats, on the phone and on the tablet. */
@OptIn(ExperimentalRoborazziApi::class)
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w384dp-h824dp-xhdpi")
class StatsScreenshotTest(private val theme: String) {
    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun themes() = listOf("dark", "light", "black")
    }

    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private var ui by mutableStateOf(StatsUi())
    private var online by mutableStateOf(true)
    private var update by mutableStateOf(false)
    private var text by mutableStateOf(1f)

    @Before
    fun fixed() {
        Locale.setDefault(Locale.UK)
        TimeZone.setDefault(TimeZone.getTimeZone("UTC"))
    }

    // Read at 14:05 UTC.
    private fun of(stats: PcStats, history: StatsHistory = SampleRigs.minute(stats), fresh: Boolean = true) =
        StatsUi(stats, 14 * 3_600_000L + 5 * 60_000L, fresh, history = history)

    private fun show() = compose.setContent {
        val colors = when (theme) { "dark" -> DarkColors; "light" -> LightColors; else -> BlackColors }
        TetherTheme(colors) {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, text)) {
                Box(Modifier.fillMaxSize().background(LocalColors.current.window)) {
                    WithBottomBar(Tab.Stats, {}) { StatsScreen(ui, online, update) }
                }
            }
        }
    }

    private fun shot(name: String) {
        compose.waitForIdle()
        captureScreenRoboImage("${System.getProperty("tether.shots")}/$name-$theme.png")
    }

    private fun lower(name: String) {
        repeat(4) { compose.onNode(hasScrollAction()).performTouchInput { swipeUp() } }
        shot(name)
    }

    private fun rigs(place: String) {
        show()
        ui = of(SampleRigs.calm)
        shot("stats-$place")
        ui = of(SampleRigs.hot, SampleRigs.minute(SampleRigs.hot, rises = true))
        shot("stats-$place-hot")
        ui = of(SampleRigs.little)
        shot("stats-$place-little")
        ui = of(SampleRigs.much, SampleRigs.minute(SampleRigs.much, without = 20..29))
        shot("stats-$place-much")
    }

    @Test
    fun phone() {
        rigs("phone")
        lower("stats-phone-much-lower")
    }

    @Test
    fun phone_states() {
        show()
        ui = StatsUi()
        shot("stats-phone-reading")
        ui = StatsUi(failed = true)
        shot("stats-phone-failed")
        update = true
        shot("stats-phone-update")
        update = false
        online = false
        ui = of(SampleRigs.calm, fresh = false)
        shot("stats-phone-old")
    }

    @Test
    fun phone_large_text() {
        text = 2f
        show()
        ui = of(SampleRigs.hot, SampleRigs.minute(SampleRigs.hot, rises = true))
        shot("stats-phone-large")
        lower("stats-phone-large-lower")
        ui = of(SampleRigs.much)
        shot("stats-phone-large-much-lower")
    }

    @Test
    @Config(qualifiers = "w1318dp-h824dp-land-xhdpi")
    fun tablet() {
        rigs("tablet")
        lower("stats-tablet-much-lower")
        online = false
        ui = of(SampleRigs.calm, fresh = false)
        shot("stats-tablet-old")
    }

    @Test
    @Config(qualifiers = "w1318dp-h824dp-land-xhdpi")
    fun tablet_large_text() {
        text = 2f
        show()
        ui = of(SampleRigs.hot, SampleRigs.minute(SampleRigs.hot, rises = true))
        shot("stats-tablet-large")
    }

    @Test
    @Config(qualifiers = "w824dp-h1318dp-port-xhdpi")
    fun tablet_upright() = rigs("upright")

    /** Half of the tablet, and a phone on its side. */
    @Test
    @Config(qualifiers = "w659dp-h824dp-xhdpi")
    fun tablet_half() = rigs("half")

    @Test
    @Config(qualifiers = "w824dp-h384dp-land-xhdpi")
    fun phone_lying() = rigs("lying")
}
