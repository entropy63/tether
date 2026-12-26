package app.tether.phone

import android.content.Intent
import android.content.pm.ActivityInfo
import android.media.AudioManager
import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertWidthIsAtLeast
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import app.tether.phone.clip.BootReceiver
import app.tether.phone.clip.Conditions
import app.tether.phone.clip.SyncStatus
import app.tether.phone.clip.idleStatus
import app.tether.phone.data.PcStore
import app.tether.phone.find.RingActivity
import app.tether.phone.find.RingScreen
import app.tether.phone.link.Command
import app.tether.phone.link.Phase
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.clip.ClipboardTab
import app.tether.phone.ui.clip.HistoryLock
import app.tether.phone.ui.home.confirmationFor
import app.tether.phone.ui.clip.SetupActions
import app.tether.phone.ui.keys.KeysScreen
import app.tether.phone.ui.keys.KeysUi
import app.tether.phone.ui.theme.TetherTheme
import app.tether.phone.widget.ConfirmCard
import app.tether.phone.widget.finishWithin
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.io.File
import java.io.IOException

/** Small windows and large fonts: what has to be pressed stays there to press. */
@RunWith(RobolectricTestRunner::class)
class SmallWindowTest {
    @get:Rule val compose = createComposeRule()

    private fun show(fontScale: Float = 1f, content: @Composable () -> Unit) {
        compose.setContent {
            val density = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(density.density, fontScale)) {
                TetherTheme(dark = true) { content() }
            }
        }
        compose.waitForIdle()
    }

    private fun pressable(text: String, height: Int = 48) {
        compose.onNodeWithText(text).assertIsDisplayed().assertHeightIsAtLeast(height.dp)
    }

    private fun ringing(fontScale: Float = 1f) {
        // Without a test clock the pulsing rings would draw frames for ever.
        Settings.Global.putFloat(
            RuntimeEnvironment.getApplication().contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 0f,
        )
        show(fontScale) { RingScreen("Ali-PC", {}) }
        pressable("Stop ringing", 56)
    }

    @Test
    @Config(qualifiers = "w823dp-h336dp-land-xhdpi")
    fun stop_ringing_is_there_in_landscape() = ringing()

    @Test
    @Config(qualifiers = "w384dp-h400dp-xhdpi")
    fun stop_ringing_is_there_in_split_screen_at_large_font() = ringing(2f)

    private fun keys() {
        show { KeysScreen(KeysUi("Ali-PC", enabled = true, modifiers = true), {}) }
        pressable("Show keyboard")
        compose.onNodeWithText("Esc").assertIsDisplayed()
    }

    @Test
    @Config(qualifiers = "w384dp-h400dp-xhdpi")
    fun the_toggles_stay_in_a_small_window() {
        show { KeysScreen(KeysUi("Ali-PC", enabled = true, modifiers = true), {}) }
        listOf("Ctrl", "Win", "Alt", "Shift").forEach { pressable(it) }
        pressable("Show keyboard")
    }

    @Test
    @Config(qualifiers = "w823dp-h300dp-land-xhdpi")
    fun the_keyboard_button_is_there_in_landscape() {
        keys()
        pressable("Left click", 40)
    }

    @Test
    @Config(qualifiers = "w384dp-h300dp-xhdpi")
    fun the_keyboard_button_is_there_in_split_screen() = keys()

    private fun widgetQuestion() = show(2f) {
        ConfirmCard(confirmationFor(Command.ShutDown, "Ali-PC")!!, {}, {})
    }

    @Test
    @Config(qualifiers = "w384dp-h800dp-xhdpi")
    fun confirm_buttons_grow_with_the_font() {
        widgetQuestion()
        // Two lines, not "Shut ...".
        compose.onNodeWithTag("confirm").assertIsDisplayed().assertHeightIsAtLeast(70.dp)
    }

    @Test
    @Config(qualifiers = "w640dp-h280dp-land-xhdpi")
    fun the_widgets_question_scrolls_in_landscape() {
        widgetQuestion()
        compose.onNodeWithTag("confirm").performScrollTo().assertIsDisplayed().assertHeightIsAtLeast(48.dp)
    }

    @Test
    @Config(qualifiers = "w384dp-h800dp-xhdpi")
    fun clipboard_controls_are_not_squeezed_away_at_large_font() {
        val clipboard = FakeClipboard()
        show(2f) {
            ClipboardTab(
                clipboard, HistoryLock(), FakeCheck(), lockHistory = false, dots = true,
                turnSyncOn = {}, setup = SetupActions(), now = { CLIP_NOW }, decodeOn = Dispatchers.Unconfined,
            )
        }
        compose.onNodeWithText("Select").assertIsDisplayed().assertWidthIsAtLeast(40.dp)
        compose.onNodeWithTag("row meeting").performTouchInput { longClick() }
        compose.onNodeWithTag("row link").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Copy 2 together").assertIsDisplayed().assertWidthIsAtLeast(150.dp)
    }

    @Test
    fun shared_rows_stop_growing_their_text_at_a_limit() {
        var inside = 0f
        show(2f) { TextUpTo { inside = LocalDensity.current.fontScale } }
        assertEquals(1.3f, inside, 0.001f)
    }
}

@RunWith(RobolectricTestRunner::class)
class RoughEdgesTest {
    @get:Rule val folder = TemporaryFolder()

    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private val audio get() = app.getSystemService(AudioManager::class.java)

    @Test
    fun an_update_of_the_app_starts_sync_again() {
        app.settings.setSync(true)
        BootReceiver().onReceive(app, Intent(Intent.ACTION_MY_PACKAGE_REPLACED))
        assertNotNull(shadowOf(app).nextStartedService)
        app.settings.setSync(false)
        shadowOf(app).clearStartedServices()
        BootReceiver().onReceive(app, Intent(Intent.ACTION_MY_PACKAGE_REPLACED))
        assertNull(shadowOf(app).nextStartedService)
    }

    @Test
    fun a_restart_in_mid_ring_puts_the_alarm_volume_back() {
        audio.setStreamVolume(AudioManager.STREAM_ALARM, audio.getStreamMaxVolume(AudioManager.STREAM_ALARM), 0)
        app.getSharedPreferences("find", 0).edit().putInt("volume", 2).commit()
        BootReceiver().onReceive(app, Intent(Intent.ACTION_BOOT_COMPLETED))
        assertEquals(2, audio.getStreamVolume(AudioManager.STREAM_ALARM))
    }

    @Test
    fun opening_tether_while_it_rings_shows_the_stop_button() {
        Settings.Global.putFloat(app.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 0f)
        app.ringer.ring(1001)
        shadowOf(app).clearNextStartedActivities()
        Robolectric.buildActivity(MainActivity::class.java).setup()
        shadowOf(android.os.Looper.getMainLooper()).idle()
        assertEquals(RingActivity::class.java.name, shadowOf(app).nextStartedActivity?.component?.className)
        app.ringer.stop()
    }

    /** Android keeps what was asked for the screen's direction when it ends the app behind another. */
    @Test
    fun only_the_first_activity_of_the_app_frees_a_direction_that_was_left() {
        fun begun(): Int {
            val it = Robolectric.buildActivity(MainActivity::class.java)
            it.get().requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
            return it.create().get().requestedOrientation
        }
        assertEquals("the app was ended", ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED, begun())
        // Made anew by the turn that the full preview asked for: freed, it would turn back.
        assertEquals("the app goes on", ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE, begun())
    }

    @Test
    fun a_full_phone_keeps_the_old_copy_instead_of_closing_the_app() {
        val place = folder.newFolder()
        // A folder where the new file would be written makes the write fail.
        listOf("status", "state.json", "pc.json", "identity.bin").forEach {
            File(place, "$it.new/in-the-way").mkdirs()
        }
        val store = PcStore(place, FlipBox())
        store.saveStatus(Phase.Online)
        store.saveRecord("""{"pc":"ab","name":"Ali-PC"}""")
        assertNull(store.status())
        assertNull(store.record())
        // The pairing itself must not be lost without a word.
        assertThrows(IOException::class.java) { store.saveIdentity(byteArrayOf(1, 2, 3)) }
    }

    @Test
    fun taken_away_network_access_is_not_shown_as_waiting() {
        val now = Conditions(
            sync = true, historyOpen = true, paired = true, localNetwork = false, online = true, interactive = true,
        )
        assertEquals(SyncStatus.NoLocalNetwork, idleStatus(now, transferring = false))
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun a_slow_widget_tap_ends_the_broadcast_and_goes_on() = runTest {
        var finished = 0
        var done = false
        val gate = CompletableDeferred<Unit>()
        finishWithin(this, 8_000, { finished++ }) {
            gate.await()
            done = true
        }
        advanceTimeBy(7_999)
        runCurrent()
        assertEquals(0, finished)
        advanceTimeBy(2)
        runCurrent()
        assertEquals(1, finished)
        gate.complete(Unit)
        runCurrent()
        assertEquals(true, done)
        assertEquals(1, finished)
    }
}
