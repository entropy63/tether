package app.tether.phone

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.ComponentActivity
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import app.tether.phone.data.CameraLocked
import app.tether.phone.link.LinkUi
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.ui.StopWords
import app.tether.phone.ui.home.CameraLine
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.settings.CameraActions
import app.tether.phone.ui.settings.CameraMissing
import app.tether.phone.ui.settings.CameraSettings
import app.tether.phone.ui.settings.CameraTile
import app.tether.phone.ui.settings.CameraUi
import app.tether.phone.ui.settings.cameraMissing
import app.tether.phone.ui.settings.rememberCameraSettings
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.TetherTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** The group "PC camera" in Settings, and its line on Home. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class CameraTileTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()
    private var ui by mutableStateOf(CameraUi())
    private val done = mutableListOf<Any>()

    private fun show() = compose.setContent {
        TetherTheme(DarkColors) {
            CameraTile(
                ui,
                CameraActions(
                    on = { done.add("on $it") }, front = { done.add("front $it") }, locked = { done.add(it) },
                    light = { done.add("light $it") }, vibrate = { done.add("vibrate $it") }, choose = { done.add("this one") },
                    sound = { done.add("sound $it") }, openSettings = { done.add("settings") },
                ),
            )
        }
    }

    private fun switch(title: String) = compose.onNode(isToggleable() and hasText(title))

    @Test
    fun off_at_first_it_is_one_row() {
        show()
        switch("Use as the PC's camera").assertIsOff()
        compose.onNodeWithText("Apps on your PC can turn on this phone's camera. At home only.").assertExists()
        for (row in listOf("Camera", "When locked", "Light up the screen", "Vibrate")) {
            compose.onNodeWithText(row).assertDoesNotExist()
        }
        switch("Use as the PC's camera").performClick()
        assertEquals(listOf<Any>("on true"), done)
    }

    @Test
    fun on_it_has_every_choice() {
        ui = CameraUi(on = true)
        show()
        switch("Use as the PC's camera").assertIsOn()
        compose.onNodeWithText("Front").assertIsSelected()
        compose.onNodeWithText("Turn on").assertIsSelected()
        switch("Light up the screen").assertIsOff().performClick()
        switch("Vibrate").assertIsOff().performClick()
        compose.onNodeWithText("Back").assertHeightIsAtLeast(48.dp).performClick()
        compose.onNodeWithText("Ask first").assertHeightIsAtLeast(48.dp).performClick()
        assertEquals(listOf("light true", "vibrate true", "front false", CameraLocked.Ask), done)
    }

    @Test
    fun the_microphone_is_off_at_first_and_says_when_it_is_refused() {
        ui = CameraUi(on = true)
        show()
        switch("Microphone for recordings").assertIsOff().performClick()
        compose.onNodeWithText("The microphone is not allowed").assertDoesNotExist()
        ui = CameraUi(on = true, sound = true)
        switch("Microphone for recordings").assertIsOn()
        compose.onNodeWithText("Open settings").assertDoesNotExist()
        ui = CameraUi(on = true, soundRefused = true)
        switch("Microphone for recordings").assertIsOff()
        compose.onNodeWithText("The microphone is not allowed").assertExists()
        compose.onNode(hasClickAction() and hasText("Open settings")).assertHeightIsAtLeast(48.dp).performClick()
        assertEquals(listOf<Any>("sound true", "settings"), done)
    }

    /** Android asks when it is turned on, and not before; after a "no" the way leads to its settings. */
    @Test
    @Suppress("DEPRECATION")
    fun turning_the_microphone_on_brings_androids_question() {
        val app = RuntimeEnvironment.getApplication() as TetherApp
        lateinit var settings: CameraSettings
        compose.setContent {
            val prefs by app.settings.prefs.collectAsState()
            settings = rememberCameraSettings(app.camera, prefs, LinkUi(Phase.Online, "My-PC", PcState(), PcState()))
        }
        val window = shadowOf(compose.activity)
        fun press(on: Boolean) = compose.runOnIdle { settings.actions.sound(on) }
        fun shown() = compose.runOnIdle { settings.ui.sound to settings.ui.soundRefused }
        assertEquals(false to false, shown())
        assertNull(window.lastRequestedPermission)
        press(true)
        val asked = compose.runOnIdle { window.lastRequestedPermission }
        assertEquals(listOf(Manifest.permission.RECORD_AUDIO), asked.requestedPermissions.toList())
        compose.runOnIdle {
            compose.activity.onRequestPermissionsResult(asked.requestCode, asked.requestedPermissions, intArrayOf(PackageManager.PERMISSION_DENIED))
        }
        assertEquals("off as before", false to true, shown())
        press(true)
        val way = compose.runOnIdle { window.nextStartedActivityForResult?.intent ?: window.nextStartedActivity }
        assertEquals(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, way.action)
        // Allowed there.
        shadowOf(app).grantPermissions(Manifest.permission.RECORD_AUDIO)
        compose.activityRule.scenario.moveToState(Lifecycle.State.STARTED).moveToState(Lifecycle.State.RESUMED)
        assertEquals(false to false, shown())
        press(true)
        assertEquals(true to false, shown())
        press(false)
        assertEquals(false to false, shown())
    }

    /** As the other switches: it stays as it is and says what it waits for. */
    @Test
    fun while_tether_is_stopped_it_waits() {
        ui = CameraUi(on = true, stopped = true)
        show()
        switch("Use as the PC's camera").assertIsOn()
        compose.onNodeWithText(StopWords.WAITS).assertExists()
        compose.onNodeWithText("Apps on your PC can turn on", substring = true).assertDoesNotExist()
    }

    @Test
    fun a_device_that_cannot_vibrate_has_no_row_for_it() {
        ui = CameraUi(on = true, vibrate = null)
        show()
        compose.onNodeWithText("Vibrate").assertDoesNotExist()
        compose.onNodeWithText("Light up the screen").assertExists()
    }

    @Test
    @Config(qualifiers = "w1318dp-h800dp-land-xhdpi")
    fun a_tablet_is_called_one() {
        ui = CameraUi(on = true, other = "My phone")
        show()
        compose.onNodeWithText("Apps on your PC can turn on this tablet's camera. At home only.").assertExists()
        compose.onNodeWithText("Use this tablet").assertExists()
    }

    @Test
    fun another_device_is_the_camera_now() {
        ui = CameraUi(on = true, other = "My tablet")
        show()
        compose.onNodeWithText("My tablet is the camera now").assertExists()
        compose.onNode(hasClickAction() and hasText("Use this phone")).assertHeightIsAtLeast(48.dp).performClick()
        assertEquals(listOf<Any>("this one"), done)
    }

    @Test
    fun says_what_is_missing() {
        show()
        for ((missing, words) in mapOf(
            CameraMissing.Permission to "Not allowed yet. Allow the camera for Tether in Android's settings.",
            CameraMissing.OldPc to "Update Tether on your PC.",
            CameraMissing.OffOnPc to "Turn it on in Tether on the PC too, in Phones.",
            CameraMissing.Notices to "Allow notifications too: with them Tether asks you for a tap when Android wants one.",
        )) {
            ui = CameraUi(on = true, missing = missing)
            compose.onNodeWithText(words).assertExists()
        }
    }

    @Test
    fun the_first_thing_that_is_missing_comes_first() {
        val old = PcState()
        fun missing(on: Boolean = true, allowed: Boolean = true, denied: Boolean = false, pc: PcState? = old.copy(camera = true), notices: Boolean = true, unlimited: Boolean = true) =
            cameraMissing(on, allowed, denied, pc, notices, unlimited)
        assertEquals(CameraMissing.Permission, missing(allowed = false, pc = old, notices = false))
        assertEquals(CameraMissing.OldPc, missing(pc = old, notices = false))
        assertEquals(CameraMissing.OffOnPc, missing(pc = old.copy(camera = false), notices = false))
        assertEquals(CameraMissing.Notices, missing(notices = false, unlimited = false))
        assertEquals(CameraMissing.Battery, missing(unlimited = false))
        assertNull(missing())
        // Never heard of: nothing is claimed of it.
        assertNull(missing(pc = null))
        // Off: only a refusal matters.
        assertNull(missing(on = false, allowed = false, pc = old, notices = false))
        assertEquals(CameraMissing.Permission, missing(on = false, allowed = false, denied = true))
    }

    /** Stopping ends the camera, so there is never something to say of both. */
    @Test
    fun home_has_one_line_or_the_other() {
        var stopped by mutableStateOf(false)
        compose.setContent {
            TetherTheme(DarkColors) {
                HomeScreen(homeUi(LinkUi(Phase.Online, "My-PC", PcState(), PcState())), HomeActions(), stopped = stopped, top = { CameraLine({}, {}) })
            }
        }
        compose.onNodeWithText("PC camera is on").assertExists()
        compose.onNodeWithText(StopWords.NOW).assertDoesNotExist()
        stopped = true
        compose.onNodeWithText(StopWords.NOW).assertExists()
        compose.onNodeWithText("PC camera is on").assertDoesNotExist()
    }

    @Test
    fun the_line_on_home_stops_and_flips() {
        compose.setContent { TetherTheme(DarkColors) { CameraLine({ done.add("stop") }, { done.add("flip") }) } }
        compose.onNodeWithText("PC camera is on").assertExists()
        compose.onNodeWithText("Stop").assertHeightIsAtLeast(48.dp).performClick()
        compose.onNodeWithText("Flip").assertHeightIsAtLeast(48.dp).performClick()
        assertEquals(listOf<Any>("stop", "flip"), done)
    }
}
