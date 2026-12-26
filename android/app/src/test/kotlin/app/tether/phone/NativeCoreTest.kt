package app.tether.phone

import app.tether.phone.data.PcStore
import app.tether.phone.link.Answer
import app.tether.phone.link.Command
import app.tether.phone.link.LinkCode
import app.tether.phone.link.LinkMixerPort
import app.tether.phone.link.Mic
import app.tether.phone.link.MixerFeed
import app.tether.phone.link.NativeLink
import app.tether.phone.link.Network
import app.tether.phone.link.OnceResult
import app.tether.phone.link.PcRepository
import app.tether.phone.link.Phase
import app.tether.phone.link.Projection
import app.tether.phone.link.TimerAction
import app.tether.phone.ui.setup.pcNameInCode
import app.tether.phone.widget.WidgetButton
import app.tether.phone.widget.WidgetButtons
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assume.assumeNotNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.File

/**
 * The real core, built for this machine, against the pretend PC over loopback.
 * Runs only with `-PhostNativeTest=true`.
 */
@RunWith(RobolectricTestRunner::class)
class NativeCoreTest {
    @get:Rule val folder = TemporaryFolder()

    @Test
    fun pair_control_and_forget_through_the_real_core() {
        val program = System.getProperty("tether.fakePc")
        assumeNotNull(program)
        val pcFolder = folder.newFolder("pc")
        val fake = ProcessBuilder(program, "127.0.0.1", pcFolder.path).inheritIO().start()
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val qrFile = File(pcFolder, "qr.txt")
            val deadline = System.currentTimeMillis() + 10_000
            while (!qrFile.exists() || qrFile.length() == 0L) {
                check(System.currentTimeMillis() < deadline) { "the pretend PC did not start" }
                Thread.sleep(100)
            }
            val store = PcStore(folder.newFolder("phone"), FlipBox())
            val wifi = object : Network {
                override fun useWifi() = true
                override fun watch(onChange: () -> Unit) {}
                override fun stopWatching() {}
            }
            val repository = PcRepository(
                NativeLink(), store, wifi, scope, Dispatchers.IO, System::currentTimeMillis,
            ) { true }

            runBlocking {
                assertEquals(Answer.Error(LinkCode.BadCode), repository.pair("tether1:nonsense", "Test phone"))
                // The name shown before agreeing is read from the real code.
                assertEquals("Test-PC", pcNameInCode(qrFile.readText().trim()))
                assertEquals(Answer.Ok(Unit), repository.pair(qrFile.readText(), "Test phone"))
                repository.setVisible(true)
                val ui = withTimeout(10_000) { repository.ui.first { it.phase == Phase.Online } }
                assertEquals("Test-PC", ui.pcName)
                assertEquals(42, ui.state?.volume)
                assertEquals(listOf("Speakers", "Headphones"), ui.state?.outputs?.map { it.name })

                suspend fun run(command: Command) = (repository.run(command) as Answer.Ok).value
                assertEquals(10, run(Command.SetVolume(10)).volume)
                assertEquals(true, run(Command.SetMuted(true)).muted)
                assertEquals("headphones", run(Command.SetOutput("headphones")).outputs.first { it.current }.id)
                assertEquals(Projection.Duplicate, run(Command.SetProjection(Projection.Duplicate)).projection)
                assertEquals(false, run(Command.SetLights(false)).lights)
                val scaled = run(Command.SetScale(0, 0, 125)).scales.single()
                assertEquals(true, 125 in scaled.choices)
                run(Command.KeepScale)
                assertEquals(true, run(Command.SetTvMode(true)).tvMode)
                assertEquals(true, run(Command.SetPhoneAudioPaused(true)).phoneAudioPaused)
                val timer = run(Command.StartTimer(30, TimerAction.ShutDown)).timer
                assertNotNull(timer)
                assertEquals(1800L, timer!!.totalSecs)
                assertEquals(TimerAction.ShutDown, timer.then)
                assertEquals(null, run(Command.CancelTimer).timer)
                listOf(Command.PlayPause, Command.NextTrack, Command.Lock, Command.Sleep, Command.Restart, Command.ShutDown)
                    .forEach { run(it) }
                assertEquals(Answer.Error(LinkCode.Invalid), repository.run(Command.SetOutput("nope")))

                // The mixer, on a connection of its own, as while its menu is open.
                val feed = MixerFeed(LinkMixerPort(NativeLink(), store, wifi) { true }, gapMs = 10)
                feed.start()
                try {
                    val first = withTimeout(10_000) { feed.ui.first { it.apps != null } }
                    assertEquals(listOf("Spotify", "System sounds"), first.apps?.map { it.name })
                    assertEquals(true, repository.ui.value.state?.mixer)
                    run(Command.SetAppVolume("a1", 40))
                    run(Command.SetAppMuted("a1", true))
                    val after = withTimeout(10_000) {
                        feed.ui.first { ui -> ui.apps?.first()?.let { it.volume == 40 && it.muted } == true }
                    }
                    assertEquals(first.rev + 2, after.rev)
                    assertEquals(Answer.Error(LinkCode.Invalid), repository.run(Command.SetAppMuted("gone", true)))
                } finally {
                    feed.stop()
                }

                repository.setVisible(false)
                assertEquals(OnceResult.Done, repository.once { WidgetButtons.command(WidgetButton.TvMode, it) })
                repository.forget()
            }

            // Everything arrived, in the words the PC reads.
            val log = File(pcFolder, "commands.log").readText()
            listOf(
                "set_volume", "set_muted", "set_output", "set_projection", "set_lights", "set_tv_mode",
                "set_scale", "keep_scale",
                "set_phone_audio_paused", "start_timer", "cancel_timer", "play_pause", "next_track",
                "lock", "sleep", "restart", "shut_down", "set_app_volume", "set_app_muted",
            ).forEach { check("\"do\":\"$it\"" in log) { "$it missing from the PC's log" } }
        } finally {
            scope.cancel()
            fake.destroy()
        }
    }

    /** Skipped while the core or the pretend PC knows nothing of a microphone. */
    @Test
    fun the_microphone_through_the_real_core() {
        val program = System.getProperty("tether.fakePc")
        assumeNotNull(program)
        val pcFolder = folder.newFolder("mic pc")
        val fake = ProcessBuilder(program, "127.0.0.1", pcFolder.path).inheritIO().start()
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val qr = File(pcFolder, "qr.txt")
            val wifi = object : Network {
                override fun useWifi() = true
                override fun watch(onChange: () -> Unit) {}
                override fun stopWatching() {}
            }
            val store = PcStore(folder.newFolder("mic phone"), FlipBox())
            val repository = PcRepository(
                NativeLink(), store, wifi, scope, Dispatchers.IO, System::currentTimeMillis,
            ) { true }
            runBlocking {
                withTimeout(10_000) { while (qr.length() == 0L) delay(100) }
                assertEquals(Answer.Ok(Unit), repository.pair(qr.readText(), "Test phone"))
                repository.setVisible(true)
                val mic = withTimeout(10_000) { repository.ui.first { it.phase == Phase.Online } }.state?.mic
                assumeNotNull(mic)
                suspend fun run(command: Command) = (repository.run(command) as Answer.Ok).value.mic
                val other = !mic!!.muted
                assertEquals(Mic(mic.volume, other), run(Command.SetMicMuted(other)))
                assertEquals(Mic(40, other), run(Command.SetMicVolume(40)))
                assertEquals(Mic(40, mic.muted), run(Command.SetMicMuted(mic.muted)))
                repository.setVisible(false)
            }
        } finally {
            scope.cancel()
            fake.destroy()
        }
    }
}
