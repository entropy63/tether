package app.tether.phone.link

import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** Mirrors `tether_link::types::Command`; [json] is exactly what the Rust side reads. */
sealed class Command(private val name: String) {
    data object Sleep : Command("sleep")
    data object Restart : Command("restart")
    data object ShutDown : Command("shut_down")
    data object Lock : Command("lock")
    data class StartTimer(val minutes: Int, val then: TimerAction) : Command("start_timer") {
        override fun JsonObjectBuilder.arguments() {
            put("minutes", minutes)
            put("then", then.wire)
        }
    }
    data object CancelTimer : Command("cancel_timer")
    data class SetVolume(val percent: Int) : Command("set_volume") {
        override fun JsonObjectBuilder.arguments() {
            put("percent", percent)
        }
    }
    data class SetMuted(val muted: Boolean) : Command("set_muted") {
        override fun JsonObjectBuilder.arguments() {
            put("muted", muted)
        }
    }
    data object PlayPause : Command("play_pause")
    data object NextTrack : Command("next_track")
    /** Only for a PC that tells what it plays ([PcState.song]). */
    data object PreviousTrack : Command("previous_track")
    data class SetOutput(val id: String) : Command("set_output") {
        override fun JsonObjectBuilder.arguments() {
            put("id", id)
        }
    }
    data class SetProjection(val mode: Projection) : Command("set_projection") {
        override fun JsonObjectBuilder.arguments() {
            put("mode", mode.wire)
        }
    }
    data class SetLights(val on: Boolean) : Command("set_lights") {
        override fun JsonObjectBuilder.arguments() {
            put("on", on)
        }
    }
    data class SetTvMode(val on: Boolean) : Command("set_tv_mode") {
        override fun JsonObjectBuilder.arguments() {
            put("on", on)
        }
    }
    /** All three parts together; `sound` is `null` to leave the sound to Windows. */
    data class SetTvSettings(val settings: TvSettings) : Command("set_tv_settings") {
        override fun JsonObjectBuilder.arguments() {
            put("screen", settings.screen.wire)
            put("lights", settings.lights.wire)
            put("sound", settings.sound?.id)
        }
    }
    data class SetPhoneAudioPaused(val paused: Boolean) : Command("set_phone_audio_paused") {
        override fun JsonObjectBuilder.arguments() {
            put("paused", paused)
        }
    }
    /** One app in the PC's volume mixer; `id` is one the PC listed. */
    data class SetAppVolume(val id: String, val percent: Int) : Command("set_app_volume") {
        override fun JsonObjectBuilder.arguments() {
            put("id", id)
            put("percent", percent)
        }
    }
    data class SetAppMuted(val id: String, val muted: Boolean) : Command("set_app_muted") {
        override fun JsonObjectBuilder.arguments() {
            put("id", id)
            put("muted", muted)
        }
    }
    /** The PC's microphone; only for a PC that tells of one ([PcState.mic]). */
    data class SetMicVolume(val percent: Int) : Command("set_mic_volume") {
        override fun JsonObjectBuilder.arguments() {
            put("percent", percent)
        }
    }
    data class SetMicMuted(val muted: Boolean) : Command("set_mic_muted") {
        override fun JsonObjectBuilder.arguments() {
            put("muted", muted)
        }
    }

    /** A new display scale; it goes back by itself unless [KeepScale] follows. */
    data class SetScale(val x: Int, val y: Int, val percent: Int) : Command("set_scale") {
        override fun JsonObjectBuilder.arguments() {
            put("x", x)
            put("y", y)
            put("percent", percent)
        }
    }
    data object KeepScale : Command("keep_scale")

    /** Whether a monitor on trial keeps the phone's shape, or goes back now. */
    data class KeepShape(val keep: Boolean) : Command("keep_shape") {
        override fun JsonObjectBuilder.arguments() {
            put("keep", keep)
        }
    }

    /** Every monitor shows only black, or what is on it again. Only for a PC that tells of it ([PcState.black]). */
    data class SetBlack(val on: Boolean) : Command("set_black") {
        override fun JsonObjectBuilder.arguments() {
            put("on", on)
        }
    }

    /** An app of the PC's Start menu; `id` is one the PC listed. Only while [PcState.apps]. */
    data class OpenApp(val id: String) : Command("open_app") {
        override fun JsonObjectBuilder.arguments() {
            put("id", id)
        }
    }

    protected open fun JsonObjectBuilder.arguments() {}

    fun json(): String = buildJsonObject {
        put("do", name)
        arguments()
    }.toString()
}

enum class TimerAction(val wire: String) {
    Sleep("sleep"),
    ShutDown("shut_down"),
}

enum class Projection(val wire: String) {
    PcOnly("pc_only"),
    Duplicate("duplicate"),
    Extend("extend"),
    SecondOnly("second_only"),
}
