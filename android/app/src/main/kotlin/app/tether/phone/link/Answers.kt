package app.tether.phone.link

import app.tether.phone.screen.ListedSize
import app.tether.phone.screen.PcSize
import app.tether.phone.screen.PcSizes
import app.tether.phone.screen.ShapeNow
import app.tether.phone.sound.MediaAction
import java.nio.ByteBuffer
import java.util.Base64
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.add
import kotlinx.serialization.json.addJsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import kotlinx.serialization.json.putJsonObject

/** The codes of `LinkError::code` in the shared core. */
enum class LinkCode(val wire: String) {
    Unreachable("unreachable"),
    NotPaired("not_paired"),
    BadCode("bad_code"),
    CodeExpired("code_expired"),
    /** The person at the PC did not allow this phone. */
    Declined("declined"),
    WrongPc("wrong_pc"),
    Protocol("protocol"),
    Invalid("invalid"),
    Unavailable("unavailable"),
    Failed("failed"),
    /** No network at all. */
    NoNetwork("no_network"),
    /** Not on the home Wi-Fi, and no away address is known. */
    NoAway("no_away"),
    /** Only the home network will do. */
    NotHome("not_home"),
    /** Only this app says it: the other computer that is to wake the PC did not answer. */
    NoHelper("no_helper"),
    /** The switch for the camera on the PC is off. */
    CameraOff("camera_off"),
    /** Another phone is the PC's camera. */
    CameraTaken("camera_taken"),
    /** The PC says that this connection does not come from home. */
    CameraHome("camera_home"),
    /** That call is over. */
    CameraGone("camera_gone"),
    /** The PC could not keep the photo, and says so there. */
    PhotoSpace("photo_space"),
    PhotoDisk("photo_disk"),
    ;

    companion object {
        fun of(wire: String): LinkCode = entries.firstOrNull { it.wire == wire } ?: Protocol
    }
}

sealed interface Answer<out T> {
    data class Ok<T>(val value: T) : Answer<T>
    data class Error(val code: LinkCode) : Answer<Nothing>
}

data class AudioOutput(val id: String, val name: String, val current: Boolean)

/** The PC's microphone. [muted] only when Windows' default one and the one for calls both are. */
data class Mic(val volume: Int, val muted: Boolean)

data class TimerState(val then: TimerAction, val totalSecs: Long, val remainingSecs: Long)

/** One app in the PC's volume mixer. [id] is opaque. */
data class MixerApp(
    val id: String,
    val name: String,
    val volume: Int,
    val muted: Boolean = false,
    /** It is making sound now. */
    val playing: Boolean = false,
)

/** The PC's volume mixer. [rev] only says which list this is. */
data class Mixer(val rev: Long, val apps: List<MixerApp>)

/** One app of the PC's Start menu. [id] is opaque; with another [stamp] its icon may be another one. */
data class PcApp(val id: String, val name: String, val stamp: Long)

/** The PC's Start menu, in the PC's order. [rev] only says which list this is. */
data class PcApps(val rev: Long, val apps: List<PcApp>) {
    /** The same JSON the core sends, for keeping the list. */
    fun toJson(): String = buildJsonObject {
        put("rev", rev.toULong().toString())
        putJsonArray("apps") {
            apps.forEach {
                addJsonObject {
                    put("id", it.id)
                    put("name", it.name)
                    put("stamp", it.stamp)
                }
            }
        }
    }.toString()

    companion object {
        /** More is no Start menu. */
        const val MOST = 400
        const val NAME_LENGTH = 64
        /** Icons in one request. */
        const val ICONS_AT_ONCE = 12
        private val ID = Regex("[0-9a-fA-F]{16}")

        /** Icons are stored under this name, so it is never anything else. */
        fun isId(text: String) = ID.matches(text)
    }
}

/** An app's icon as the PC sends it, before any of it is decoded: a small PNG, with its end. */
fun isIcon(png: ByteArray): Boolean {
    if (png.size !in PNG_HEAD.size + 8 + PNG_END.size..ICON_BYTES) return false
    if (PNG_HEAD.indices.any { png[it] != PNG_HEAD[it] }) return false
    val end = png.size - PNG_END.size
    if (PNG_END.indices.any { png[end + it] != PNG_END[it] }) return false
    val sizes = ByteBuffer.wrap(png, PNG_HEAD.size, 8)
    return sizes.getInt() in 1..ICON_SIDE && sizes.getInt() in 1..ICON_SIDE
}

private const val ICON_SIDE = 96
private const val ICON_BYTES = 40 * 1024

/** What every PNG begins with, up to its width. */
private val PNG_HEAD =
    byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13) + "IHDR".encodeToByteArray()

/** And its last chunk, which is always the same. */
private val PNG_END =
    ByteArray(4) + "IEND".encodeToByteArray() + byteArrayOf(0xAE.toByte(), 0x42, 0x60, 0x82.toByte())

/** What the PC is like now. `null` means the PC cannot do or tell that. */
data class PcState(
    val volume: Int? = null,
    val muted: Boolean? = null,
    val outputs: List<AudioOutput> = emptyList(),
    val projection: Projection? = null,
    val lights: Boolean? = null,
    val tvMode: Boolean? = null,
    val timer: TimerState? = null,
    val phoneAudioPaused: Boolean? = null,
    /** The PC takes mouse and keyboard input. */
    val input: Boolean = false,
    /** The PC can be asked for its [PcStats]. */
    val stats: Boolean = false,
    /** The person at the PC is looking for this phone: a number for that one call. */
    val ring: Long? = null,
    /** The PC can list each app's volume. */
    val mixer: Boolean = false,
    /** The PC can hold Ctrl, Win, Alt and Shift, and press letters as keys. */
    val modifiers: Boolean = false,
    /** The PC can spread a pointer move over the time it took. */
    val smooth: Boolean = false,
    /** The PC has a middle mouse button. */
    val middle: Boolean = false,
    /** The PC can be asked for its screen in 1440 lines; an older one refuses that. */
    val p1440: Boolean = false,
    /** Whether a monitor may take the phone's shape: a switch at the PC. `null`: none there can. */
    val matchShape: Boolean? = null,
    /** Whether a screen may have another size while the phone watches: the same switch. `null`: it cannot. */
    val pcSize: Boolean? = null,
    /** What TV mode does; `null` from a PC that cannot be told. */
    val tvSettings: TvSettings? = null,
    /** TV mode is on and its sound output did not appear. */
    val tvSoundMissing: Boolean = false,
    /** A wait can also tell when the phone-audio pause changes on the PC. */
    val audioWatch: Boolean = false,
    /** Whether the screen may be watched; `null` when this PC cannot show it. */
    val screen: Boolean? = null,
    /** Each screen's Windows display scale; empty when it may not be changed. */
    val scales: List<ScreenScale> = emptyList(),
    /** `null` from a PC without a microphone, and from an older one. */
    val mic: Mic? = null,
    /** This phone may list the PC's apps and open one. */
    val apps: Boolean = false,
    /** The PC knows the gamepad, and phones may use its mouse and keyboard. It says nothing of the driver. */
    val gamepad: Boolean = false,
    /** This phone's mouse, keyboard and touches reach the PC's administrator windows too: a switch on the PC. */
    val adminWindows: Boolean = false,
    /** This phone may add another device; `false` while it is away from home, `null` from a PC that cannot. */
    val invite: Boolean? = null,
    /** The PC tells what it plays, and knows the track before. */
    val song: Boolean = false,
    /**
     * Whether the PC's downloads may be seen and steered: a switch there. `null` from a PC that has none to
     * show: it drops the link on every request about them. See docs/downloads.md.
     */
    val downloads: Boolean? = null,
    /** Whether the switch for the phone's camera is on there; `null` from a PC that cannot use one: it is told nothing of it. */
    val camera: Boolean? = null,
    /** Which device that PC asks for its camera; `null`: none is chosen, or it has not heard of this one's. */
    val cameraChosen: ChosenCamera? = null,
    /** Which side of this one it uses. */
    val cameraFront: Boolean? = null,
    /** Whether the PC's monitors are black now; `null` from a PC that cannot do that. */
    val black: Boolean? = null,
) {
    /** The same JSON the core sends, for remembering the last state. */
    fun toJson(): String = buildJsonObject {
        put("volume", volume)
        put("muted", muted)
        putJsonArray("outputs") {
            outputs.forEach {
                addJsonObject {
                    put("id", it.id)
                    put("name", it.name)
                    put("current", it.current)
                }
            }
        }
        put("projection", projection?.wire)
        put("lights", lights)
        put("tv_mode", tvMode)
        if (timer != null) {
            putJsonObject("timer") {
                put("then", timer.then.wire)
                put("total_secs", timer.totalSecs)
                put("remaining_secs", timer.remainingSecs)
            }
        }
        put("phone_audio_paused", phoneAudioPaused)
        put("input", input)
        put("stats", stats)
        put("ring", ring)
        put("mixer", mixer)
        put("modifiers", modifiers)
        put("smooth", smooth)
        put("middle", middle)
        put("p1440", p1440)
        matchShape?.let { put("match_shape", it) }
        pcSize?.let { put("pc_size", it) }
        tvSettings?.let { tv ->
            putJsonObject("tv_settings") {
                put("screen", tv.screen.wire)
                put("lights", tv.lights.wire)
                put("sound", tv.sound?.let { buildJsonObject { put("id", it.id); put("name", it.name) } } ?: JsonNull)
            }
        }
        put("tv_note", if (tvSoundMissing) "sound_missing" else null)
        put("audio_watch", audioWatch)
        put("screen", screen)
        putJsonArray("scales") {
            scales.forEach {
                addJsonObject {
                    put("x", it.x)
                    put("y", it.y)
                    put("percent", it.percent)
                    put("recommended", it.recommended)
                    putJsonArray("choices") { it.choices.forEach { choice -> add(choice) } }
                    it.undo?.let { back -> putJsonObject("undo") { put("percent", back) } }
                }
            }
        }
        put("mic", mic?.let { buildJsonObject { put("volume", it.volume); put("muted", it.muted) } } ?: JsonNull)
        put("apps", apps)
        put("gamepad", gamepad)
        put("admin_windows", adminWindows)
        put("invite", invite)
        put("song", song)
        downloads?.let { put("downloads", it) }
        camera?.let { put("camera", it) }
        black?.let { put("black", it) }
        cameraChosen?.let {
            putJsonObject("camera_chosen") {
                put("here", it.here)
                put("name", it.name)
            }
        }
        cameraFront?.let { put("camera_front", it) }
    }.toString()
}

/**
 * The Windows display scale of one screen, by its corner on the PC's desktop. [undo]
 * is what it goes back to by itself unless the new one is kept.
 */
data class ScreenScale(
    val x: Int,
    val y: Int,
    val percent: Int,
    val recommended: Int,
    val choices: List<Int>,
    val undo: Int? = null,
)

/** What TV mode does to the screen. */
enum class TvScreen(val wire: String, val label: String) {
    SecondOnly("second_only", "Second screen only"),
    Duplicate("duplicate", "Duplicate"),
    Extend("extend", "Extend"),
    Keep("keep", "Don't change"),
}

/** What TV mode does to the lights. */
enum class TvLights(val wire: String, val label: String) {
    Off("off", "Off"),
    Color("color", "TV mode color set on the PC"),
    Keep("keep", "Don't change"),
}

data class TvSound(val id: String, val name: String)

/** `sound` is `null` when Windows is left to decide. */
data class TvSettings(
    val screen: TvScreen = TvScreen.SecondOnly,
    val lights: TvLights = TvLights.Off,
    val sound: TvSound? = null,
)

/** What ended a wait: a call for this phone, or the phone-audio pause as it is now. */
data class Woken(val ring: Long?, val paused: Boolean?)

data class Opened(val handle: Long, val record: String)

/** Why Windows will not take input from Tether right now. */
enum class Blocked(val wire: String) {
    AdminWindow("admin_window"),
    LockScreen("lock_screen"),
}

/** Bytes used of bytes there are. */
data class Usage(val used: Long, val total: Long)

/** One graphics card. */
data class GpuStats(val name: String, val percent: Int? = null, val celsius: Int? = null, val memory: Usage? = null)

/** One drive with a letter. */
data class DiskStats(
    val name: String,
    val space: Usage? = null,
    val activePercent: Int? = null,
    val read: Long? = null,
    val write: Long? = null,
)

/** One reading of the PC. `null` means the PC cannot tell. */
data class PcStats(
    val cpuPercent: Int? = null,
    val cpuMhz: Long? = null,
    val cpuCelsius: Int? = null,
    val memory: Usage? = null,
    val gpuName: String? = null,
    val gpuPercent: Int? = null,
    val gpuCelsius: Int? = null,
    /** The drive Windows is on. */
    val disk: Usage? = null,
    val diskName: String? = null,
    /** Bytes a second. */
    val netDown: Long? = null,
    val netUp: Long? = null,
    val uptimeSecs: Long? = null,
    /** Every graphics card and drive; both empty from an older PC. */
    val gpus: List<GpuStats> = emptyList(),
    val disks: List<DiskStats> = emptyList(),
)

/** Reads the JSON answers of the core. Anything unreadable becomes [LinkCode.Protocol]. */
object Answers {
    fun state(text: String): Answer<PcState> = read(text) { stateOf(it as JsonObject) }

    fun open(text: String): Answer<Opened> = read(text) {
        val ok = it as JsonObject
        Opened(
            handle = (ok.getValue("handle") as JsonPrimitive).longOrNull!!,
            record = (ok.getValue("record") as JsonObject).toString(),
        )
    }

    /** What became of one batch of input. */
    fun input(text: String): Answer<Blocked?> = read(text) {
        val wire = (it as JsonObject).text("blocked")
        wire?.let { code -> Blocked.entries.first { blocked -> blocked.wire == code } }
    }

    /** The call waiting for this phone, if any. */
    fun ring(text: String): Answer<Long?> = read(text) { (it as JsonObject).number("ring") }

    fun woken(text: String): Answer<Woken> = read(text) {
        val o = it as JsonObject
        Woken(o.number("ring"), o.flag("paused"))
    }

    /** Whether the PC in this state answer takes the phone sound requests. */
    fun phoneSound(text: String): Answer<Boolean> =
        read(text) { (it as JsonObject).flag("phone_sound") == true }

    /** What the PC asks of the phone's media. Anything not on the list is left out. */
    fun media(text: String): Answer<List<MediaAction>> = read(text) {
        (it as JsonArray).mapNotNull { one -> mediaAction(one as JsonObject) }
    }

    private fun mediaAction(o: JsonObject): MediaAction? = when (o.text("do")) {
        "play_pause" -> MediaAction.PlayPause
        "next" -> MediaAction.Next
        "previous" -> MediaAction.Previous
        "song_picture" -> MediaAction.SongPicture
        "set_volume" -> o.number("percent")?.takeIf { it in 0..100 }?.let { MediaAction.SetVolume(it.toInt()) }
        "set_muted" -> o.flag("muted")?.let { MediaAction.SetMuted(it) }
        else -> null
    }

    /** The volume mixer, or `null` when it has not changed. */
    fun mixer(text: String): Answer<Mixer?> = read(text) { ok ->
        if (ok is JsonNull) return@read null
        val o = ok as JsonObject
        Mixer(
            // All 64 bits of it: it is only ever handed back.
            rev = o.primitive("rev")!!.content.toULong().toLong(),
            apps = (o.getValue("apps") as JsonArray).map {
                val app = it as JsonObject
                MixerApp(
                    id = app.text("id")!!,
                    name = app.text("name")!!,
                    volume = app.number("volume")!!.toInt().coerceIn(0, 100),
                    muted = app.flag("muted") == true,
                    playing = app.flag("playing") == true,
                )
            }.distinctBy { it.id },
        )
    }

    /** What the PC plays, or `null` when that has not changed. */
    fun song(text: String): Answer<SongNow?> = read(text) { ok ->
        if (ok is JsonNull) return@read null
        val o = ok as JsonObject
        SongNow(
            // All 64 bits of it, as with the mixer.
            rev = o.primitive("rev")!!.content.toULong().toLong(),
            song = (o["song"] as? JsonObject)?.let {
                Song(
                    title = it.text("title")!!,
                    artist = it.text("artist").orEmpty(),
                    app = it.text("app").orEmpty(),
                    playing = it.flag("playing") == true,
                    positionMs = it.number("position_ms")?.coerceAtLeast(0),
                    lengthMs = it.number("length_ms")?.takeIf { ms -> ms > 0 },
                    speed = it.number("speed")?.toInt()?.coerceIn(0, 1000) ?: 100,
                    next = it.flag("next") == true,
                    previous = it.flag("previous") == true,
                    picture = it.text("picture"),
                )
            },
        )
    }

    /** A code for another device, and how it stands. */
    fun invite(text: String): Answer<Invite> = read(text) {
        val o = it as JsonObject
        when (o.text("is")) {
            "shown" -> Invite.Shown(o.text("code")!!, o.number("secs")!!)
            "open" -> Invite.Open(o.number("secs")!!)
            "asks" -> Invite.Asks(o.number("id")!!, o.text("name")!!, o.text("becomes"), o.number("secs")!!)
            "added" -> Invite.Added(o.text("name")!!)
            else -> Invite.Over(InviteStop.of(o.text("why")))
        }
    }

    /** The PC's Start menu, or `null` when it is still the list named. */
    fun apps(text: String): Answer<PcApps?> = read(text) { if (it is JsonNull) null else appsOf(it as JsonObject) }

    fun storedApps(json: String): PcApps? = runCatching { appsOf(Json.parseToJsonElement(json) as JsonObject) }.getOrNull()

    private fun appsOf(o: JsonObject): PcApps {
        val list = o.getValue("apps") as JsonArray
        require(list.size <= PcApps.MOST)
        return PcApps(
            // All 64 bits of it, as with the mixer.
            rev = o.primitive("rev")!!.content.toULong().toLong(),
            // One that cannot be shown or opened does not cost the others.
            apps = list.mapNotNull { app(it as? JsonObject) }.distinctBy { it.id },
        )
    }

    private fun app(o: JsonObject?): PcApp? {
        val id = o?.text("id")?.takeIf(PcApps::isId) ?: return null
        val stamp = o.number("stamp")?.takeIf { it in 0..0xFFFF_FFFF } ?: return null
        val line = o.text("name").orEmpty().map { if (it.isISOControl()) ' ' else it }.joinToString("").trim()
        if (line.isEmpty()) return null
        val end = if (line.codePointCount(0, line.length) <= PcApps.NAME_LENGTH) line.length
        else line.offsetByCodePoints(0, PcApps.NAME_LENGTH)
        return PcApp(id, line.substring(0, end), stamp)
    }

    /**
     * The icons for some of the apps [asked] about. `null` for one that has none, or none
     * that can be shown. One that is not there must be asked for again.
     */
    fun appIcons(text: String, asked: List<String>): Answer<Map<String, ByteArray?>> = read(text) { ok ->
        val list = ok as JsonArray
        require(list.size <= PcApps.ICONS_AT_ONCE)
        val icons = list.mapNotNull { it as? JsonObject }
            .mapNotNull { one -> one.text("id")?.takeIf { it in asked }?.let { it to picture(one["png"]) } }
            .toMap()
        // Else the same question would be asked for ever.
        require(icons.isNotEmpty())
        icons
    }

    private fun picture(png: JsonElement?): ByteArray? = runCatching {
        Base64.getDecoder().decode((png as JsonPrimitive).contentOrNull!!)
    }.getOrNull()?.takeIf(::isIcon)

    /** What a screen of the PC can be set to. One that makes no sense does not cost the others. */
    fun screenSizes(text: String): Answer<PcSizes> = read(text) { ok ->
        val o = ok as JsonObject
        val list = (o.getValue("sizes") as JsonArray).mapNotNull { it as? JsonObject }.mapNotNull { one ->
            val width = one.number("width")?.toInt() ?: return@mapNotNull null
            val height = one.number("height")?.toInt() ?: return@mapNotNull null
            ListedSize(PcSize(width, height), one.flag("saved") == true, one.flag("own") == true)
                .takeIf { width in 1..16_384 && height in 1..16_384 }
        }
        val said = o.text("why")
        PcSizes(
            list.distinctBy { it.size }.take(PcSizes.MOST),
            // A newer PC may have a reason this app does not know.
            said?.let { ShapeNow.entries.firstOrNull { it.wire == said } ?: ShapeNow.Failed },
        )
    }

    fun stats(text: String): Answer<PcStats> = read(text) { statsOf(it as JsonObject) }

    /** The record to store. */
    fun record(text: String): Answer<String> = read(text) { (it as JsonObject).toString() }

    fun done(text: String): Answer<Unit> = read(text) { }

    fun pcName(record: String): String? = runCatching {
        ((Json.parseToJsonElement(record) as JsonObject)["name"] as JsonPrimitive).contentOrNull
    }.getOrNull()?.takeIf { it.isNotBlank() }

    fun storedState(json: String): PcState? = runCatching {
        stateOf(Json.parseToJsonElement(json) as JsonObject)
    }.getOrNull()

    internal fun <T> read(text: String, ok: (JsonElement) -> T): Answer<T> = try {
        val answer = Json.parseToJsonElement(text) as JsonObject
        val error = answer["error"]
        if (error != null) {
            Answer.Error(LinkCode.of((error as JsonPrimitive).contentOrNull.orEmpty()))
        } else {
            Answer.Ok(ok(answer.getValue("ok")))
        }
    } catch (e: RuntimeException) {
        Answer.Error(LinkCode.Protocol)
    }

    internal fun JsonObject.primitive(key: String): JsonPrimitive? =
        this[key]?.takeUnless { it is JsonNull } as? JsonPrimitive

    internal fun JsonObject.text(key: String) = primitive(key)?.contentOrNull
    internal fun JsonObject.flag(key: String) = primitive(key)?.booleanOrNull
    internal fun JsonObject.number(key: String) = primitive(key)?.longOrNull

    private fun stateOf(o: JsonObject): PcState = PcState(
        volume = o.primitive("volume")?.intOrNull?.coerceIn(0, 100),
        muted = o.flag("muted"),
        outputs = (o["outputs"] as? JsonArray).orEmpty().map {
            val output = it as JsonObject
            AudioOutput(output.text("id")!!, output.text("name")!!, output.flag("current") == true)
        },
        projection = o.text("projection")?.let { wire -> Projection.entries.firstOrNull { it.wire == wire } },
        lights = o.flag("lights"),
        tvMode = o.flag("tv_mode"),
        timer = (o["timer"] as? JsonObject)?.let { timer ->
            TimerState(
                then = TimerAction.entries.first { it.wire == timer.text("then") },
                totalSecs = timer.number("total_secs")!!,
                remainingSecs = timer.number("remaining_secs")!!,
            )
        },
        phoneAudioPaused = o.flag("phone_audio_paused"),
        input = o.flag("input") == true,
        stats = o.flag("stats") == true,
        ring = o.number("ring"),
        mixer = o.flag("mixer") == true,
        modifiers = o.flag("modifiers") == true,
        smooth = o.flag("smooth") == true,
        middle = o.flag("middle") == true,
        p1440 = o.flag("p1440") == true,
        matchShape = o.flag("match_shape"),
        pcSize = o.flag("pc_size"),
        tvSettings = (o["tv_settings"] as? JsonObject)?.let { tv ->
            TvSettings(
                // Something newer than this app knows is shown as left alone.
                screen = TvScreen.entries.firstOrNull { it.wire == tv.text("screen") } ?: TvScreen.Keep,
                lights = TvLights.entries.firstOrNull { it.wire == tv.text("lights") } ?: TvLights.Keep,
                sound = (tv["sound"] as? JsonObject)?.let { TvSound(it.text("id")!!, it.text("name").orEmpty()) },
            )
        },
        tvSoundMissing = o.text("tv_note") == "sound_missing",
        audioWatch = o.flag("audio_watch") == true,
        screen = o.flag("screen"),
        scales = (o["scales"] as? JsonArray).orEmpty().mapNotNull { each ->
            val scale = each as? JsonObject ?: return@mapNotNull null
            ScreenScale(
                x = scale.number("x")?.toInt() ?: return@mapNotNull null,
                y = scale.number("y")?.toInt() ?: return@mapNotNull null,
                percent = scale.number("percent")?.toInt() ?: return@mapNotNull null,
                recommended = scale.number("recommended")?.toInt() ?: return@mapNotNull null,
                choices = (scale["choices"] as? JsonArray).orEmpty()
                    .mapNotNull { (it as? JsonPrimitive)?.content?.toIntOrNull() },
                undo = (scale["undo"] as? JsonObject)?.number("percent")?.toInt(),
            )
        },
        mic = (o["mic"] as? JsonObject)?.let { mic ->
            mic.percent("volume")?.let { Mic(it, muted = mic.flag("muted") == true) }
        },
        apps = o.flag("apps") == true,
        gamepad = o.flag("gamepad") == true,
        adminWindows = o.flag("admin_windows") == true,
        invite = o.flag("invite"),
        song = o.flag("song") == true,
        downloads = o.flag("downloads"),
        camera = o.flag("camera"),
        cameraChosen = (o["camera_chosen"] as? JsonObject)?.let {
            ChosenCamera(it.flag("here") ?: return@let null, it.text("name").orEmpty())
        },
        cameraFront = o.flag("camera_front"),
        black = o.flag("black"),
    )

    private fun JsonObject.percent(key: String) = number(key)?.coerceIn(0, 100)?.toInt()

    private fun JsonObject.usage(key: String) = (this[key] as? JsonObject)?.let {
        Usage(it.number("used")!!, it.number("total")!!)
    }

    private fun statsOf(o: JsonObject) = PcStats(
        cpuPercent = o.percent("cpu_percent"),
        cpuMhz = o.number("cpu_mhz"),
        cpuCelsius = o.number("cpu_celsius")?.toInt(),
        memory = o.usage("memory"),
        gpuName = o.text("gpu_name")?.takeIf { it.isNotBlank() },
        gpuPercent = o.percent("gpu_percent"),
        gpuCelsius = o.number("gpu_celsius")?.toInt(),
        disk = o.usage("disk"),
        diskName = o.text("disk_name")?.takeIf { it.isNotBlank() },
        netDown = o.number("net_down"),
        netUp = o.number("net_up"),
        uptimeSecs = o.number("uptime_secs"),
        gpus = (o["gpus"] as? JsonArray).orEmpty().take(8).map {
            val gpu = it as JsonObject
            GpuStats(
                gpu.text("name").orEmpty(), gpu.percent("percent"),
                gpu.number("celsius")?.toInt(), gpu.usage("memory"),
            )
        },
        disks = (o["disks"] as? JsonArray).orEmpty().take(26).map {
            val disk = it as JsonObject
            DiskStats(
                disk.text("name").orEmpty(), disk.usage("space"), disk.percent("active_percent"),
                disk.number("read"), disk.number("write"),
            )
        },
    )
}
