package app.tether.phone.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import app.tether.phone.R
import app.tether.phone.link.Command
import app.tether.phone.link.Song
import app.tether.phone.link.SongFeed
import app.tether.phone.link.SongUi
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlin.math.ceil
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow

/**
 * What the PC plays, or `null`: then the box for the sound stays as it is without a song.
 * It asks the PC only while it is on the screen, the app is in front and [on], which is
 * for a PC that is there and tells of it (`PcState.song`).
 */
@Composable
fun rememberPcSong(on: Boolean, newFeed: () -> SongFeed): SongUi? {
    var feed by remember { mutableStateOf<SongFeed?>(null) }
    LifecycleStartEffect(on) {
        feed = if (on) newFeed().also { it.start() } else null
        onStopOrDispose {
            feed?.stop()
            feed = null
        }
    }
    val none = remember { MutableStateFlow<SongUi?>(null) }
    val ui by (feed?.ui ?: none).collectAsState()
    return ui
}

/**
 * The colours in a music box. On a picture they are the same in every theme: white on the
 * dark one's window colour. Without a picture they are the theme's.
 */
private class Ink(
    val text: Color,
    val quiet: Color,
    val link: Color,
    val key: Color,
    val play: Color,
    val onPlay: Color,
    val track: Color,
    val fill: Color,
    val selected: Color,
    val onSelected: Color,
    val edge: Color,
    val danger: Color,
    val dangerFill: Color,
)

private val OnPicture = Ink(
    text = Color.White,
    quiet = Color.White,
    link = Color.White,
    key = DarkColors.window.copy(alpha = 0.62f),
    play = Color.White,
    onPlay = DarkColors.window,
    track = Color.White.copy(alpha = 0.3f),
    fill = Color.White,
    selected = DarkColors.selected,
    onSelected = DarkColors.onSelected,
    edge = DarkColors.accent,
    danger = DarkColors.danger,
    dangerFill = DarkColors.dangerFill,
)

/**
 * White is read on this whatever the picture is: 4.9 to 1 at the top of an all white one,
 * where 4.5 is needed, and more further down.
 */
private val Veil = Brush.verticalGradient(
    listOf(DarkColors.window.copy(alpha = 0.6f), DarkColors.window.copy(alpha = 0.84f)),
)

@Composable
private fun ink(ui: SongUi): Ink {
    val colors = LocalColors.current
    if (ui.picture != null) return OnPicture
    return remember(colors) {
        Ink(
            text = colors.text, quiet = colors.muted, link = colors.accent, key = colors.raise,
            play = colors.accent, onPlay = colors.onAccent, track = colors.raise, fill = colors.accent,
            selected = colors.selected, onSelected = colors.onSelected, edge = colors.accent,
            danger = colors.danger, dangerFill = colors.dangerFill,
        )
    }
}

/** The middle of [picture], as much of it as fills this. */
private fun DrawScope.cover(picture: ImageBitmap) {
    val scale = maxOf(size.width / picture.width, size.height / picture.height)
    val part = IntSize((size.width / scale).roundToInt(), (size.height / scale).roundToInt())
    drawImage(
        picture, IntOffset((picture.width - part.width) / 2, (picture.height - part.height) / 2), part,
        dstSize = IntSize(ceil(size.width).toInt(), ceil(size.height).toInt()), filterQuality = FilterQuality.Medium,
    )
}

/**
 * A tile with the picture behind all of it. The picture never changes its size. Beside
 * something taller the [content] stays at the bottom.
 */
@Composable
private fun SongTile(ui: SongUi, modifier: Modifier, head: @Composable () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val colors = LocalColors.current
    // Drawn, not painted with `paint`: that would fill all the height it is offered.
    val behind = ui.picture?.let { picture -> Modifier.drawBehind { cover(picture) }.background(Veil) }
        ?: Modifier.background(colors.card)
    Column(
        modifier.clip(RoundedCornerShape(18.dp)).then(behind).padding(14.dp),
        verticalArrangement = Arrangement.SpaceBetween,
    ) {
        head()
        Column(content = content)
    }
}

/**
 * The PC's sound while it plays something, in all the width: with a bar for the time and
 * the track before. For a phone across the page and for a tablet's column.
 */
@Composable
fun SongWide(
    ui: SongUi,
    home: HomeUi,
    run: (Command) -> Unit,
    /** The menu with each PC app's volume. */
    mixer: () -> Unit,
    /** The clock [SongUi.at] was taken from, in milliseconds. */
    clock: () -> Long,
    modifier: Modifier = Modifier,
) {
    val ink = ink(ui)
    val song = ui.song
    SongTile(ui, modifier.testTag("song-wide"), { SongHead(song.app.ifEmpty { "Sound" }, ink, home, mixer) }) {
        Spacer(Modifier.height(24.dp))
        SongName(song, inter(21f, 750), inter(14f, 550), ink)
        SongTime(ui, clock, ink)
        Keys(Modifier.padding(top = 14.dp)) {
            if (home.muteShown) MuteKey(home, ink, 48.dp, Modifier.weight(1f), run)
            Key(R.drawable.ic_previous, "Previous track", home.enabled && song.previous, ink, 48.dp, Modifier.weight(1f)) {
                run(Command.PreviousTrack)
            }
            PlayKey(ui, home, ink, 48.dp, Modifier.weight(1.35f), run)
            Key(R.drawable.ic_next, "Next track", home.enabled && song.next, ink, 48.dp, Modifier.weight(1f)) {
                run(Command.NextTrack)
            }
            home.mic?.let { mic ->
                val muted = mic.live && mic.mic.muted
                Key(
                    if (muted) R.drawable.ic_mic_off else R.drawable.ic_mic,
                    if (muted) "Unmute the microphone" else "Mute the microphone",
                    mic.live, ink, 48.dp, Modifier.weight(1f).testTag("mic"),
                    fill = if (muted) ink.dangerFill else ink.key, tint = if (muted) ink.danger else ink.text,
                    edge = ink.danger.takeIf { muted },
                ) { run(Command.SetMicMuted(!muted)) }
            }
        }
        if (home.volumeShown) {
            Row(
                Modifier.padding(top = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Glyph(R.drawable.ic_speaker, 20.dp, ink.text)
                Box(Modifier.weight(1f).padding(end = 10.dp)) { SongVolume(home, ink, run) }
            }
        }
    }
}

/** The PC's sound while it plays something, for half the width of a phone. */
@Composable
fun SongSmall(
    ui: SongUi,
    home: HomeUi,
    run: (Command) -> Unit,
    /** The menu with each PC app's volume. */
    mixer: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val ink = ink(ui)
    val song = ui.song
    SongTile(ui, modifier.testTag("song-small"), { SongHead("Sound", ink, home, mixer) }) {
        Spacer(Modifier.height(12.dp))
        SongName(song, inter(16f, 750), inter(12.5f, 550), ink)
        if (home.volumeShown) SongVolume(home, ink, run) else Spacer(Modifier.height(10.dp))
        Keys {
            if (home.muteShown) MuteKey(home, ink, 40.dp, Modifier.weight(1f), run)
            PlayKey(ui, home, ink, 40.dp, Modifier.weight(1f), run)
            Key(R.drawable.ic_next, "Next track", home.enabled && song.next, ink, 40.dp, Modifier.weight(1f)) {
                run(Command.NextTrack)
            }
        }
        home.mic?.let { MicKey(it, ink, run) }
    }
}

/** In all the width, so that Arabic starts at the right. */
@Composable
private fun SongName(song: Song, title: TextStyle, artist: TextStyle, ink: Ink) {
    // Each by its own letters, whatever the phone's language is.
    fun TextStyle.own() = copy(textDirection = TextDirection.Content)
    Label(song.title, title.own(), Modifier.fillMaxWidth().semantics { heading() }.testTag("song-title"), ink.text, lines = 2)
    if (song.artist.isNotEmpty()) {
        Label(song.artist, artist.own(), Modifier.fillMaxWidth().padding(top = 2.dp), ink.quiet, lines = 1)
    }
}

/** What the box is, and the link to each app's volume. As the title of the box without a song. */
@Composable
private fun SongHead(title: String, ink: Ink, home: HomeUi, mixer: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        TextUpTo(BESIDE) { Label(title, inter(12.5f, 650), Modifier.weight(1f), ink.quiet, lines = 1) }
        if (home.mixerShown) {
            Box(
                Modifier
                    .clip(RoundedCornerShape(8.dp))
                    .clickable(home.enabled, role = Role.Button, onClickLabel = "App volume", onClick = mixer)
                    .padding(horizontal = 6.dp)
                    .testTag("mixer"),
            ) { TextUpTo(BESIDE) { Label("Apps ›", inter(12.5f, 700), color = ink.link, lines = 1) } }
        }
    }
}

/** Where the song is. It counts on by itself, only while somebody can see it. */
@Composable
private fun SongTime(ui: SongUi, clock: () -> Long, ink: Ink) {
    val song = ui.song
    val length = song.lengthMs ?: return
    if (song.positionMs == null) return
    var now by remember(song, ui.at) { mutableLongStateOf(clock()) }
    val owner = LocalLifecycleOwner.current
    LaunchedEffect(song, ui.at, owner) {
        if (!song.playing || song.speed <= 0) return@LaunchedEffect
        owner.lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                now = clock()
                val at = song.after(now - ui.at) ?: break
                if (at >= length) break
                // To its next whole second.
                delay(((1000 - at % 1000) * 100 / song.speed).coerceAtLeast(50))
            }
        }
    }
    val at = song.after(now - ui.at) ?: return
    LeftToRight {
        Column(
            Modifier
                .padding(top = 14.dp)
                .testTag("song-time")
                .clearAndSetSemantics { contentDescription = "${minutes(at)} of ${minutes(length)}" },
        ) {
            Box(Modifier.fillMaxWidth().height(4.dp).clip(CircleShape).background(ink.track)) {
                Box(Modifier.fillMaxWidth((at.toFloat() / length).coerceIn(0f, 1f)).fillMaxHeight().background(ink.fill))
            }
            Row(Modifier.padding(top = 5.dp)) {
                val style = inter(11.5f, 600).copy(fontFeatureSettings = "tnum")
                Label(minutes(at), style, Modifier.weight(1f), ink.quiet)
                Label(minutes(length), style, color = ink.quiet)
            }
        }
    }
}

/** 1:24, or 1:02:03 from an hour on. */
internal fun minutes(ms: Long): String {
    val seconds = ms / 1000
    val (hours, rest) = seconds / 3600 to "%02d".format(null, seconds % 60)
    return if (hours > 0) "$hours:${"%02d".format(null, seconds / 60 % 60)}:$rest" else "${seconds / 60}:$rest"
}

/** Time and the keys of a player run from left to right in every language. */
@Composable
private fun LeftToRight(content: @Composable () -> Unit) =
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr, content = content)

@Composable
private fun Keys(modifier: Modifier = Modifier, content: @Composable RowScope.() -> Unit) =
    LeftToRight { Row(modifier, horizontalArrangement = Arrangement.spacedBy(8.dp), content = content) }

@Composable
private fun SongVolume(home: HomeUi, ink: Ink, run: (Command) -> Unit) =
    ColoredSlider(home.volume, home.enabled, "Volume", heard = home.stateAt, track = ink.track, fill = ink.fill) {
        run(Command.SetVolume(it))
    }

@Composable
private fun MuteKey(home: HomeUi, ink: Ink, height: Dp, modifier: Modifier, run: (Command) -> Unit) {
    val muted = home.muted == true
    Key(
        R.drawable.ic_mute, if (muted) "Unmute" else "Mute", home.enabled, ink, height, modifier,
        fill = if (muted) ink.selected else ink.key, tint = if (muted) ink.onSelected else ink.text,
        edge = ink.edge.takeIf { muted },
    ) { run(Command.SetMuted(!muted)) }
}

@Composable
private fun PlayKey(ui: SongUi, home: HomeUi, ink: Ink, height: Dp, modifier: Modifier, run: (Command) -> Unit) {
    val playing = ui.song.playing
    Key(
        if (playing) R.drawable.ic_pause else R.drawable.ic_play, if (playing) "Pause" else "Play",
        home.enabled, ink, height, modifier, fill = ink.play, tint = ink.onPlay,
    ) { run(Command.PlayPause) }
}

@Composable
private fun Key(
    icon: Int,
    description: String,
    enabled: Boolean,
    ink: Ink,
    height: Dp,
    modifier: Modifier,
    fill: Color = ink.key,
    tint: Color = ink.text,
    edge: Color? = null,
    onClick: () -> Unit,
) {
    val shape = RoundedCornerShape(if (height > 40.dp) 14.dp else 11.dp)
    Box(
        modifier
            .height(height)
            .clip(shape)
            .background(fill)
            .then(if (edge != null) Modifier.border(1.5.dp, edge, shape) else Modifier)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { Box(Modifier.alpha(if (enabled) 1f else 0.42f)) { Glyph(icon, 20.dp, tint, description) } }
}

/** The microphone in words, as in the box without a song. */
@Composable
private fun MicKey(ui: MicUi, ink: Ink, run: (Command) -> Unit) {
    val shape = RoundedCornerShape(11.dp)
    val muted = ui.live && ui.mic.muted
    val tint = if (muted) ink.danger else ink.text
    Row(
        Modifier
            .padding(top = 8.dp)
            .fillMaxWidth()
            .heightIn(min = 40.dp)
            .clip(shape)
            .background(if (muted) ink.dangerFill else ink.key)
            .then(if (muted) Modifier.border(1.5.dp, ink.danger, shape) else Modifier)
            .clickable(
                enabled = ui.live, role = Role.Button,
                onClickLabel = if (muted) "Unmute the microphone" else "Mute the microphone",
            ) { run(Command.SetMicMuted(!muted)) }
            .testTag("mic")
            .padding(8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Glyph(if (muted) R.drawable.ic_mic_off else R.drawable.ic_mic, 20.dp, tint)
        val now = if (!ui.live) "Mic" else if (muted) "Mic muted" else "Mic on"
        TextUpTo { Label(now, inter(13f, 650), color = tint) }
    }
}

/** How far the title of the box grows with the size of the text, as in the other boxes. */
private const val BESIDE = 1.15f
