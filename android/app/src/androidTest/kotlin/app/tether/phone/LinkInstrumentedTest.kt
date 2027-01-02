package app.tether.phone

import android.Manifest
import android.os.Build
import android.os.SystemClock
import android.util.Base64
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.lifecycle.Lifecycle
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import app.tether.phone.data.KeystoreBox
import app.tether.phone.data.PcStore
import app.tether.phone.link.Answer
import app.tether.phone.link.Command
import app.tether.phone.link.Link
import app.tether.phone.link.NativeLink
import app.tether.phone.link.Network
import app.tether.phone.link.PcRepository
import app.tether.phone.link.Phase
import app.tether.phone.link.Projection
import app.tether.phone.link.TimerAction
import app.tether.phone.ui.home.HomeActions
import app.tether.phone.ui.home.HomeScreen
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.setup.PairingController
import app.tether.phone.ui.setup.PairingFlow
import app.tether.phone.ui.setup.Permission
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.TetherTheme
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList

/**
 * On an emulator, with the real native library, against the pretend PC on the host:
 *
 *     cargo run -p tether-link --example fake-pc -- 10.0.2.2 /tmp/fake-pc &
 *     ./gradlew connectedDebugAndroidTest -PemulatorAbi=true \
 *       -Pandroid.testInstrumentationRunnerArguments.qr="$(base64 -w0 /tmp/fake-pc/qr.txt)"
 *
 * `qr` is the pairing text, as it is or in base64. A code works for two minutes and
 * once, so build first and read qr.txt just before the run. Without `qr` the pairing
 * test is skipped.
 */
@RunWith(AndroidJUnit4::class)
class LinkInstrumentedTest {
    @get:Rule val compose = createComposeRule()

    private val instrumentation = InstrumentationRegistry.getInstrumentation()

    /** The real core, noting the commands that go through it. */
    private class Recording(private val real: Link = NativeLink()) : Link by real {
        val commands = CopyOnWriteArrayList<String>()
        override fun run(handle: Long, command: String): String {
            commands += command
            return real.run(handle, command)
        }
    }

    private fun qrArgument(): String? {
        val given = InstrumentationRegistry.getArguments().getString("qr")?.trim()
        if (given.isNullOrEmpty()) return null
        return if (given.startsWith("tether1:")) given
        else String(Base64.decode(given, Base64.DEFAULT)).trim()
    }

    @Test
    fun the_app_starts() {
        ActivityScenario.launch(MainActivity::class.java).use {
            assertEquals(Lifecycle.State.RESUMED, it.state)
        }
    }

    @Test
    fun pairs_controls_and_confirms_before_shutting_down() {
        val qr = qrArgument()
        assumeTrue("no \"qr\" argument", qr != null)
        val context = instrumentation.targetContext
        if (Build.VERSION.SDK_INT >= 37) {
            instrumentation.uiAutomation.grantRuntimePermission(
                context.packageName, Manifest.permission.ACCESS_LOCAL_NETWORK,
            )
        }
        val folder = File(context.cacheDir, "instrumented-pc").apply { deleteRecursively() }
        val link = Recording()
        // The emulator reaches the host however its network looks, so Wi-Fi is taken as given.
        val wifi = object : Network {
            override fun useWifi() = true
            override fun watch(onChange: () -> Unit) {}
            override fun stopWatching() {}
        }
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val store = PcStore(folder, KeystoreBox("tether.instrumented"))
        val repository = PcRepository(
            link, store, wifi, scope, Dispatchers.IO, SystemClock::elapsedRealtime,
        ) { true }

        val pairing = PairingController(
            CoroutineScope(scope.coroutineContext + Dispatchers.Main),
            { repository.pair(it, "Emulator") },
            repository::cancelPairing,
        )

        try {
            // Pair the way a person does, with the camera's part done by hand.
            compose.setContent {
                val ui by repository.ui.collectAsState()
                TetherTheme(DarkColors) {
                    if (ui.phase == Phase.NotPaired) {
                        PairingFlow(pairing, null, Permission.Allowed, Permission.Allowed, {}, {})
                    } else {
                        HomeScreen(homeUi(ui), HomeActions(wake = repository::wake, run = repository::send))
                    }
                }
            }
            compose.runOnUiThread { pairing.scanned(qr!!) }
            compose.onNodeWithText("Pair with Test-PC?").assertExists()
            assertEquals("nothing is sent before the yes", Phase.NotPaired, repository.ui.value.phase)
            compose.onNodeWithTag("confirm").performClick()
            compose.waitUntil(15_000) { repository.ui.value.phase != Phase.NotPaired }

            runBlocking {
                repository.setVisible(true)
                withTimeout(15_000) { repository.ui.first { it.phase == Phase.Online } }

                suspend fun run(command: Command) = (repository.run(command) as Answer.Ok).value
                assertEquals(25, run(Command.SetVolume(25)).volume)
                assertEquals(true, run(Command.SetMuted(true)).muted)
                assertEquals(Projection.PcOnly, run(Command.SetProjection(Projection.PcOnly)).projection)
                assertEquals(false, run(Command.SetLights(false)).lights)
                assertEquals(600L, run(Command.StartTimer(10, TimerAction.Sleep)).timer?.totalSecs)
                assertEquals(null, run(Command.CancelTimer).timer)
            }

            val shutDown = """{"do":"shut_down"}"""

            // Asking, then changing one's mind, sends nothing.
            compose.onAllNodesWithText("Shut down")[0].performClick()
            compose.onNodeWithText("Shut down Test-PC?").assertExists()
            compose.onNodeWithText("Cancel").performClick()
            compose.waitForIdle()
            assertFalse(shutDown in link.commands)

            compose.onAllNodesWithText("Shut down")[0].performClick()
            assertFalse(shutDown in link.commands)
            compose.onNodeWithTag("confirm").performClick()
            compose.waitUntil(10_000) { shutDown in link.commands }

            compose.onNodeWithTag("TV mode").performScrollTo().performClick()
            compose.waitUntil(10_000) { repository.ui.value.state?.tvMode == true }
            assertTrue("""{"do":"set_tv_mode","on":true}""" in link.commands)
        } finally {
            repository.setVisible(false)
            runBlocking { repository.forget() }
            scope.cancel()
        }
    }
}
