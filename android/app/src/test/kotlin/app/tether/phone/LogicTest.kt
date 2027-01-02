package app.tether.phone

import app.tether.phone.link.ScreenScale
import app.tether.phone.link.TvSettings
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.AudioOutput
import app.tether.phone.link.Command
import app.tether.phone.link.LinkCode
import app.tether.phone.link.LinkUi
import app.tether.phone.link.Mic
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.link.Projection
import app.tether.phone.link.TimerAction
import app.tether.phone.link.TimerState
import app.tether.phone.ui.home.StatusDot
import app.tether.phone.ui.home.Switch
import app.tether.phone.ui.home.WakeStyle
import app.tether.phone.ui.home.confirmationFor
import app.tether.phone.ui.home.countdownText
import app.tether.phone.ui.home.customMinutes
import app.tether.phone.ui.home.durationText
import app.tether.phone.ui.home.homeUi
import app.tether.phone.ui.home.remainingSeconds
import app.tether.phone.ui.setup.PairState
import app.tether.phone.ui.setup.decodeQr
import app.tether.phone.ui.setup.cleanName
import app.tether.phone.ui.setup.pairError
import app.tether.phone.ui.setup.pcNameInCode
import app.tether.phone.ui.setup.shouldOffer
import app.tether.phone.widget.WidgetButton
import app.tether.phone.widget.WidgetButtons
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.util.Base64

val SampleState = PcState(
    volume = 42,
    muted = false,
    outputs = listOf(AudioOutput("speakers", "Speakers", true), AudioOutput("headphones", "Headphones", false)),
    projection = Projection.Extend,
    lights = true,
    tvMode = false,
    phoneAudioPaused = false,
)

class AdminWindowsTest {
    /** Said by a newer PC only, and remembered with the rest. */
    @Test
    fun only_a_pc_that_says_so_lets_administrator_windows_be_controlled() {
        assertFalse(SampleState.adminWindows)
        val old = SampleState.toJson().replace(""","admin_windows":false""", "")
        assertFalse("admin_windows" in old)
        assertEquals(SampleState, Answers.storedState(old))
        val on = SampleState.copy(adminWindows = true)
        assertEquals(on, Answers.storedState(on.toJson()))
        for (odd in listOf("null", "1", "\"on\"", "{}")) {
            val said = on.toJson().replace("\"admin_windows\":true", "\"admin_windows\":$odd")
            assertEquals(odd, false, Answers.storedState(said)?.adminWindows)
        }
    }
}

class CommandTest {
    private val all = listOf(
        Command.Sleep to """{"do":"sleep"}""",
        Command.Restart to """{"do":"restart"}""",
        Command.ShutDown to """{"do":"shut_down"}""",
        Command.Lock to """{"do":"lock"}""",
        Command.StartTimer(30, TimerAction.ShutDown) to """{"do":"start_timer","minutes":30,"then":"shut_down"}""",
        Command.CancelTimer to """{"do":"cancel_timer"}""",
        Command.SetVolume(30) to """{"do":"set_volume","percent":30}""",
        Command.SetMuted(true) to """{"do":"set_muted","muted":true}""",
        Command.PlayPause to """{"do":"play_pause"}""",
        Command.NextTrack to """{"do":"next_track"}""",
        Command.PreviousTrack to """{"do":"previous_track"}""",
        Command.SetOutput("""{0.0.0}."a\b""") to """{"do":"set_output","id":"{0.0.0}.\"a\\b"}""",
        Command.SetProjection(Projection.SecondOnly) to """{"do":"set_projection","mode":"second_only"}""",
        Command.SetLights(false) to """{"do":"set_lights","on":false}""",
        Command.SetScale(-1920, 0, 125) to """{"do":"set_scale","x":-1920,"y":0,"percent":125}""",
        Command.KeepScale to """{"do":"keep_scale"}""",
        Command.KeepShape(false) to """{"do":"keep_shape","keep":false}""",
        Command.SetTvMode(true) to """{"do":"set_tv_mode","on":true}""",
        Command.SetTvSettings(TvSettings()) to
            """{"do":"set_tv_settings","screen":"second_only","lights":"off","sound":null}""",
        Command.SetPhoneAudioPaused(true) to """{"do":"set_phone_audio_paused","paused":true}""",
        Command.SetAppVolume("a1", 40) to """{"do":"set_app_volume","id":"a1","percent":40}""",
        Command.SetAppMuted("a1", true) to """{"do":"set_app_muted","id":"a1","muted":true}""",
        Command.SetMicVolume(40) to """{"do":"set_mic_volume","percent":40}""",
        Command.SetMicMuted(true) to """{"do":"set_mic_muted","muted":true}""",
        Command.SetBlack(true) to """{"do":"set_black","on":true}""",
        Command.OpenApp("9f2c51d07a3be846") to """{"do":"open_app","id":"9f2c51d07a3be846"}""",
    )

    @Test
    fun json_is_what_the_core_reads() {
        all.forEach { (command, json) -> assertEquals(json, command.json()) }
    }

    /** Fails when the Rust enum gains, loses or renames a command. */
    @Test
    fun names_match_the_rust_enum() {
        val rust = generateSequence(File("").absoluteFile) { it.parentFile }
            .map { File(it, "crates/tether-link/src/types.rs") }
            .first { it.exists() }
            .readText()
        val body = rust.substringAfter("pub enum Command {").substringBefore("\n}\n")
        val variants = Regex("""(?m)^ {4}([A-Z]\w*)""").findAll(body).map { it.groupValues[1] }.toList()
        val snake = variants.map { it.replace(Regex("(?<=[a-z])(?=[A-Z])"), "_").lowercase() }
        val mine = all.map { it.second.substringAfter("\"do\":\"").substringBefore('"') }
        assertEquals(snake, mine)
    }
}

class AnswersTest {
    @Test
    fun a_display_scale_on_trial() {
        val text = """{"ok":{"scales":[{"x":-1920,"y":0,"percent":125,"recommended":150,
            "choices":[100,125,150],"undo":{"percent":150,"secs":12}},{"x":0,"y":0}]}}"""
        val state = (Answers.state(text) as Answer.Ok).value
        val scale = ScreenScale(-1920, 0, 125, 150, listOf(100, 125, 150), undo = 150)
        // One that says too little is left out.
        assertEquals(listOf(scale), state.scales)
    }

    @Test
    fun a_full_state() {
        val text = """{"ok":{"volume":42,"muted":false,"outputs":[{"id":"speakers","name":"Speakers","current":true}],
            "projection":"pc_only","lights":null,"tv_mode":true,
            "timer":{"then":"shut_down","total_secs":3600,"remaining_secs":3492},"phone_audio_paused":null}}"""
        val state = (Answers.state(text) as Answer.Ok).value
        assertEquals(42, state.volume)
        assertEquals(false, state.muted)
        assertEquals(listOf(AudioOutput("speakers", "Speakers", true)), state.outputs)
        assertEquals(Projection.PcOnly, state.projection)
        assertNull(state.lights)
        assertEquals(true, state.tvMode)
        assertEquals(TimerState(TimerAction.ShutDown, 3600, 3492), state.timer)
        assertNull(state.phoneAudioPaused)
        assertEquals(state, Answers.storedState(state.toJson()))
    }

    @Test
    fun the_microphone() {
        fun mic(json: String) = (Answers.state("""{"ok":{$json}}""") as Answer.Ok).value.mic
        assertEquals(Mic(70, muted = false), mic(""""mic":{"volume":70,"muted":false}"""))
        assertEquals(Mic(5, muted = true), mic(""""mic":{"volume":5,"muted":true}"""))
        // A PC without one, and one that knows nothing of it.
        assertNull(mic(""""mic":null"""))
        assertNull(mic(""""volume":3"""))
        listOf(null, Mic(70, muted = false), Mic(5, muted = true)).forEach {
            assertEquals(it, Answers.storedState(PcState(mic = it).toJson())?.mic)
        }
    }

    @Test
    fun an_empty_state_means_nothing_can_be_told() {
        assertEquals(PcState(), (Answers.state("""{"ok":{}}""") as Answer.Ok).value)
    }

    @Test
    fun every_error_code() {
        LinkCode.entries.forEach { code ->
            assertEquals(Answer.Error(code), Answers.state("""{"error":"${code.wire}"}"""))
        }
        assertEquals(Answer.Error(LinkCode.Protocol), Answers.state("""{"error":"something new"}"""))
        assertEquals(Answer.Error(LinkCode.Protocol), Answers.state("not json"))
        assertEquals(Answer.Error(LinkCode.Protocol), Answers.state("""{}"""))
    }

    @Test
    fun open_gives_the_handle_and_the_record_to_store() {
        val opened = Answers.open("""{"ok":{"handle":7,"record":{"pc":"ab","name":"My-PC","port":47820}}}""")
        val value = (opened as Answer.Ok).value
        assertEquals(7L, value.handle)
        assertEquals("""{"pc":"ab","name":"My-PC","port":47820}""", value.record)
        assertEquals("My-PC", Answers.pcName(value.record))
    }

    @Test
    fun wake_answers_null() {
        assertEquals(Answer.Ok(Unit), Answers.done("""{"ok":null}"""))
    }
}

class WidgetButtonsTest {
    @Test
    fun the_default_is_wake_sleep_tv_lights_mute() {
        assertEquals(
            listOf("Wake", "Sleep", "TV mode", "Lights", "Mute"),
            WidgetButtons.decode(null).map { it.label },
        )
    }

    @Test
    fun at_most_five_at_least_one_in_a_fixed_order() {
        var chosen = WidgetButtons.DEFAULT
        assertEquals(chosen, WidgetButtons.toggle(chosen, WidgetButton.Lock))
        chosen = WidgetButtons.toggle(chosen, WidgetButton.Sleep)
        chosen = WidgetButtons.toggle(chosen, WidgetButton.Lock)
        assertEquals(
            listOf(WidgetButton.Wake, WidgetButton.Lock, WidgetButton.TvMode, WidgetButton.Lights, WidgetButton.Mute),
            chosen,
        )
        assertEquals(listOf(WidgetButton.Wake), WidgetButtons.toggle(listOf(WidgetButton.Wake), WidgetButton.Wake))
        assertEquals(5, WidgetButtons.clean(WidgetButton.entries).size)
        assertEquals(chosen, WidgetButtons.decode(WidgetButtons.encode(chosen)))
        assertEquals(WidgetButtons.DEFAULT, WidgetButtons.decode("Nonsense,"))
    }

    @Test
    fun toggles_flip_what_the_pc_says_now() {
        fun command(b: WidgetButton, s: PcState) = WidgetButtons.command(b, s)
        assertEquals(Command.SetTvMode(true), command(WidgetButton.TvMode, SampleState))
        assertEquals(Command.SetLights(false), command(WidgetButton.Lights, SampleState))
        assertEquals(Command.SetMuted(true), command(WidgetButton.Mute, SampleState))
        assertEquals(Command.SetPhoneAudioPaused(true), command(WidgetButton.PhoneSound, SampleState))
        assertEquals(Command.SetBlack(true), command(WidgetButton.Black, SampleState.copy(black = false)))
        assertEquals(Command.SetBlack(false), command(WidgetButton.Black, SampleState.copy(black = true)))
        assertNull(command(WidgetButton.Black, SampleState))
        fun icon(black: Boolean) = WidgetButtons.icon(WidgetButton.Black, SampleState.copy(black = black))
        assertEquals(R.drawable.ic_monitor_off to R.drawable.ic_monitor, icon(false) to icon(true))
        assertNull(command(WidgetButton.TvMode, PcState()))
        assertNull(command(WidgetButton.Lights, PcState()))
        assertEquals(Command.Sleep, command(WidgetButton.Sleep, PcState()))
    }

    @Test
    fun only_restart_and_shut_down_ask_first() {
        val asking = setOf(WidgetButton.Restart, WidgetButton.ShutDown)
        WidgetButton.entries.forEach { assertEquals(it in asking, WidgetButtons.needsConfirm(it)) }
        assertEquals("Shut down My-PC?", confirmationFor(Command.ShutDown, "My-PC")?.question)
        assertEquals("Restart My-PC?", confirmationFor(Command.Restart, "My-PC")?.question)
        listOf(Command.Sleep, Command.Lock, Command.SetBlack(true), Command.CancelTimer, Command.PlayPause)
            .forEach { assertNull(confirmationFor(it, "My-PC")) }
    }
}

class HomeModelTest {
    private fun ui(phase: Phase, state: PcState? = null, last: PcState? = null) =
        homeUi(LinkUi(phase, "My-PC", state, last))

    @Test
    fun online_shows_the_state_and_no_wake() {
        val ui = ui(Phase.Online, SampleState, SampleState)
        assertTrue(ui.enabled)
        assertEquals("On", ui.status)
        assertEquals(StatusDot.Ok, ui.dot)
        assertNull(ui.wake)
        assertEquals(42, ui.volume)
        assertEquals(Switch(true), ui.lights)
        assertEquals(Projection.Extend, ui.projection)
    }

    @Test
    fun what_the_pc_cannot_do_is_hidden() {
        val none = ui(Phase.Online, PcState(), PcState())
        assertFalse(none.volumeShown)
        assertFalse(none.muteShown)
        assertFalse(none.projectionShown)
        assertTrue(none.outputs.isEmpty())
        assertNull(none.lights)
        assertNull(none.tvMode)
        assertNull(none.phoneSound)
    }

    @Test
    fun off_keeps_the_controls_disabled_with_dashes_and_a_solid_wake() {
        val ui = ui(Phase.Off, last = SampleState)
        assertFalse(ui.enabled)
        assertEquals("Can't reach PC", ui.status)
        assertEquals(WakeStyle.Solid, ui.wake)
        assertEquals(Switch(null), ui.lights)
        assertEquals(Switch(null), ui.tvMode)
        assertNull(ui.volume)
        assertNull(ui.projection)
        assertEquals(listOf("Speakers", "Headphones"), ui.outputs.map { it.name })
        assertTrue(ui.outputs.none { it.current })
    }

    @Test
    fun off_and_never_seen_assumes_the_pc_can_do_everything() {
        val ui = ui(Phase.Off)
        assertTrue(ui.volumeShown && ui.muteShown && ui.projectionShown)
        assertEquals(Switch(null), ui.tvMode)
        assertTrue(ui.outputs.isEmpty())
    }

    @Test
    fun the_status_texts() {
        assertEquals("No network", ui(Phase.NoNetwork).status)
        assertEquals(WakeStyle.Disabled, ui(Phase.NoNetwork).wake)
        assertEquals("Waking…", ui(Phase.Waking).status)
        assertEquals("This PC no longer knows this phone", ui(Phase.Forgotten).status)
        assertTrue(ui(Phase.Forgotten).offerPairAgain)
        assertTrue(ui(Phase.NoPermission).offerLocalNetwork)
    }

    @Test
    fun wake_is_there_in_every_phase_but_online() {
        val quiet = setOf(Phase.Connecting)
        val dead = setOf(Phase.NoNetwork, Phase.NoPermission, Phase.NotPaired, Phase.Forgotten, Phase.Mismatch)
        Phase.entries.forEach {
            val expected = when (it) {
                Phase.Online -> null
                in quiet -> WakeStyle.Quiet
                in dead -> WakeStyle.Disabled
                else -> WakeStyle.Solid
            }
            assertEquals("$it", expected, ui(it, SampleState.takeIf { _ -> it == Phase.Online }, SampleState).wake)
        }
    }

    @Test
    fun countdown() {
        val timer = TimerState(TimerAction.Sleep, 3600, 3492)
        assertEquals(3492L, remainingSeconds(timer, readAt = 1000, now = 1000))
        assertEquals(3489L, remainingSeconds(timer, readAt = 1000, now = 4500))
        assertEquals(0L, remainingSeconds(timer, readAt = 0, now = 10_000_000))
        assertEquals("0:58:12", countdownText(3492))
        assertEquals("24:00:00", countdownText(86_400))
        assertEquals(listOf("30 min", "1 hour", "2 hours", "1 h 30 min"), listOf(1800L, 3600, 7200, 5400).map(::durationText))
    }

    @Test
    fun custom_timer_bounds() {
        assertEquals(90, customMinutes("1", "30"))
        assertEquals(1, customMinutes("", "1"))
        assertEquals(1440, customMinutes("24", "0"))
        assertNull(customMinutes("24", "1"))
        assertNull(customMinutes("0", "0"))
        assertNull(customMinutes("", ""))
        assertNull(customMinutes("x", "1"))
    }
}

class PairingTest {
    @Test
    fun only_tether_codes_are_offered_and_not_twice() {
        assertTrue(shouldOffer("tether1:abc", PairState.Scanning, null))
        assertFalse(shouldOffer("https://example.com", PairState.Scanning, null))
        assertFalse(shouldOffer("tether1:abc", PairState.Waiting("x"), null))
        assertFalse(shouldOffer("tether1:abc", PairState.Confirm("tether1:other", "x"), null))
        assertFalse(shouldOffer("tether1:abc", PairState.Failed("x"), "tether1:abc"))
        assertTrue(shouldOffer("tether1:new", PairState.Failed("x"), "tether1:abc"))
    }

    @Test
    fun the_name_in_a_code_is_cleaned_before_it_is_shown() {
        assertEquals("My-PC", pcNameInCode(codeFor("My-PC")))
        // Line breaks, a bell, a direction override and a zero width space.
        assertEquals("My PC evil", pcNameInCode(codeFor("  My\\n\\tPC\\u0007 \\u202eevil\\u200b  ")))
        assertEquals(40, pcNameInCode(codeFor("x".repeat(500)))?.length)
        // Never half of a character that takes two.
        assertEquals("\uD83D\uDE00".repeat(40), cleanName("\uD83D\uDE00".repeat(60)))
        assertEquals("this PC", pcNameInCode(codeFor("\\u0000 ")))
        assertNull(pcNameInCode("tether1:%%%"))
        assertNull(pcNameInCode("tether1:" + Base64.getUrlEncoder().encodeToString("{}".toByteArray())))
        assertNull(pcNameInCode("tether1:" + "A".repeat(5000)))
    }

    @Test
    fun a_declined_pairing_says_so() {
        assertTrue(pairError(LinkCode.Declined).startsWith("This phone was not allowed"))
        assertEquals(LinkCode.Declined, LinkCode.of("declined"))
    }

    @Test
    fun reads_a_qr_code_from_a_camera_frame_both_ways_round() {
        val text = "tether1:" + "eyJmIjoiYWJjIiwicyI6InNlY3JldCJ9".repeat(6)
        val matrix = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, 320, 320)
        for (inverted in listOf(false, true)) {
            // Rows with padding after the picture, as cameras deliver them.
            val stride = 384
            val frame = ByteArray(stride * matrix.height) { i ->
                val x = i % stride
                val dark = x < matrix.width && matrix.get(x, i / stride)
                if (dark != inverted) 16 else 235.toByte()
            }
            assertEquals(text, decodeQr(frame, stride, matrix.width, matrix.height))
        }
        assertNull(decodeQr(ByteArray(100 * 100) { 90 }, 100, 100, 100))
    }
}

/** A pairing code as the PC draws it; [name] goes into the JSON as written. */
fun codeFor(name: String, secret: String = "s"): String = "tether1:" + Base64.getUrlEncoder().withoutPadding()
    .encodeToString("""{"f":"00","s":"$secret","p":47820,"a":["192.168.1.2"],"n":"$name"}""".toByteArray())
