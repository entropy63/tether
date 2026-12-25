package app.tether.phone.ui.clip

import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import app.tether.phone.R
import app.tether.phone.clip.ClipContent
import app.tether.phone.clip.ClipItem
import app.tether.phone.clip.ClipKind
import app.tether.phone.clip.ClipTab
import app.tether.phone.clip.Clipboard
import app.tether.phone.clip.Transfer
import app.tether.phone.clip.transferred
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.withContext

/** Small pictures already decoded, so scrolling back does not decode them again. */
class Thumbs(private val clipboard: Clipboard, private val decodeOn: CoroutineDispatcher) {
    private val cache = object : LruCache<String, ImageBitmap>(8 * 1024 * 1024) {
        override fun sizeOf(key: String, value: ImageBitmap) = value.width * value.height * 4
    }

    fun ready(id: String): ImageBitmap? = cache.get(id)

    suspend fun load(id: String): ImageBitmap? {
        ready(id)?.let { return it }
        val png = clipboard.thumb(id) ?: return null
        val picture = withContext(decodeOn) { BitmapFactory.decodeByteArray(png, 0, png.size)?.asImageBitmap() }
        return picture?.also { cache.put(id, it) }
    }
}

/** A private copy that may be seen now. */
fun visibleText(content: ClipContent?): String? = when (content) {
    is ClipContent.Text -> content.text.trim().ifEmpty { "Blank text" }
    is ClipContent.Files -> content.paths.joinToString(", ") { it.substringAfterLast('/') }
    is ClipContent.Image -> "Picture · ${content.width} × ${content.height}"
    null -> null
}

class RowActions(
    val tap: () -> Unit,
    val hold: () -> Unit,
    val show: () -> Unit,
    val hide: () -> Unit,
    val save: () -> Unit,
    val transfer: () -> Unit,
    val cancel: () -> Unit,
    /** The folder a received file is in, on the screen. */
    val folder: () -> Unit,
)

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun ClipRow(
    item: ClipItem,
    tab: ClipTab,
    dots: Boolean,
    /** Asked for with Show. */
    revealed: ClipContent?,
    clipboard: Clipboard,
    thumbs: Thumbs,
    transfer: Transfer?,
    canTransfer: Boolean,
    saving: Boolean,
    selecting: Boolean,
    ticked: Boolean,
    number: Int?,
    now: Long,
    actions: RowActions,
) {
    val colors = LocalColors.current
    // With dots off a private copy is simply shown, so it has to be read.
    val plain by produceState<ClipContent?>(null, item.id, item.copied, item.private, dots) {
        value = if (item.private && !dots && !item.away) clipboard.content(item.id) else null
    }
    val content = revealed ?: plain.takeIf { item.private && !dots }
    val text = rowText(item, tab, dots, visibleText(content), now)
    val shape = RoundedCornerShape(12.dp)
    Row(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(if (ticked) colors.selected else colors.card)
            .border(1.5.dp, if (ticked) colors.accent else Color.Transparent, shape)
            .combinedClickable(
                role = if (selecting) Role.Checkbox else Role.Button,
                onClickLabel = when {
                    selecting -> "Tick"
                    item.transferred -> "Open"
                    else -> "Copy"
                },
                onLongClickLabel = "Select",
                onLongClick = actions.hold,
                onClick = actions.tap,
            )
            .then(if (selecting) Modifier.semantics { selected = ticked } else Modifier)
            .testTag("row ${item.id}")
            .padding(horizontal = 12.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (selecting) TickBox(ticked)
        Lead(item, thumbs, hidden = item.private && content == null && dots)
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Label(
                    text.title,
                    inter(14f, if (text.hidden) 800 else 550, spacing = if (text.hidden) 0.14.em else 0.em),
                    Modifier.weight(1f, fill = false),
                    lines = if (revealed != null) 3 else 1,
                )
                text.tag?.let { tag ->
                    Box(
                        Modifier
                            .padding(start = 6.dp)
                            .clip(RoundedCornerShape(6.dp))
                            .background(if (ticked) colors.card else colors.raise)
                            .padding(horizontal = 6.dp, vertical = 1.dp),
                    ) { Label(tag, inter(11f, 700), color = colors.onSelected, lines = 1) }
                }
            }
            when {
                transfer?.failed == true ->
                    Label("Transfer failed", inter(12f, 600), Modifier.padding(top = 3.dp), colors.danger)
                transfer != null -> Progress(transfer)
                else -> Label(text.meta, inter(12f, 450), Modifier.padding(top = 3.dp), colors.muted, lines = 1)
            }
        }
        val fill = if (ticked) colors.card else colors.raise
        when {
            item.away && transfer != null && !transfer.failed ->
                SmallButton("Cancel", actions.cancel, fill = fill)
            item.away && canTransfer ->
                SmallButton(
                    if (transfer?.failed == true) "Try again" else "Transfer",
                    actions.transfer, icon = R.drawable.ic_transfer, fill = fill,
                )
            item.away -> {}
            // Being fetched again.
            transfer != null && !transfer.failed && item.transferred ->
                SmallButton("Cancel", actions.cancel, fill = fill)
            // Here, but not yet in Download/Tether: moving it needs no PC.
            transfer?.failed == true ->
                SmallButton("Try again", actions.transfer, icon = R.drawable.ic_transfer, fill = fill)
            item.private && dots ->
                if (revealed == null) {
                    SmallButton("Show", actions.show, icon = R.drawable.ic_eye, fill = fill)
                } else {
                    SmallButton("Hide", actions.hide, icon = R.drawable.ic_eye, fill = fill)
                }
            // A picture copied as such. A picture file is in Download/Tether already.
            item.kind == ClipKind.Photo && item.fileCount == 0 ->
                SmallButton("Save", actions.save, icon = R.drawable.ic_save, fill = fill, enabled = !saving)
        }
        // Not while it is moving, or failed to: the file is not in the folder then.
        if (item.transferred && transfer == null && !selecting) FolderButton(actions.folder, fill)
        if (number != null) {
            Box(
                Modifier.size(22.dp).clip(CircleShape).background(colors.accent),
                contentAlignment = Alignment.Center,
            ) { Label("$number", inter(12f, 800), color = colors.onAccent) }
        }
    }
}

/** An icon alone, with room around it for a finger. */
@Composable
private fun FolderButton(onClick: () -> Unit, fill: Color) {
    Box(
        Modifier
            .size(48.dp)
            .clip(RoundedCornerShape(12.dp))
            .clickable(role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier.size(36.dp).clip(RoundedCornerShape(9.dp)).background(fill),
            contentAlignment = Alignment.Center,
        ) { Glyph(R.drawable.ic_folder, 20.dp, description = "Show in folder") }
    }
}

@Composable
private fun TickBox(on: Boolean) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(5.dp)
    Box(
        Modifier
            .size(20.dp)
            .clip(shape)
            .background(if (on) colors.accent else Color.Transparent)
            .border(1.8.dp, if (on) colors.accent else colors.muted, shape),
        contentAlignment = Alignment.Center,
    ) { if (on) Glyph(R.drawable.ic_check, 14.dp, colors.onAccent) }
}

/** The picture itself, or an icon for the kind. A hidden private copy shows a key. */
@Composable
private fun Lead(item: ClipItem, thumbs: Thumbs, hidden: Boolean) {
    val colors = LocalColors.current
    val wanted = item.hasThumb && !hidden
    val picture by produceState(if (wanted) thumbs.ready(item.id) else null, item.id, wanted) {
        value = if (wanted) thumbs.load(item.id) else null
    }
    Box(
        Modifier.size(44.dp).clip(RoundedCornerShape(10.dp)).background(colors.raise),
        contentAlignment = Alignment.Center,
    ) {
        val shown = picture.takeIf { wanted }
        if (shown != null) {
            Image(shown, contentDescription = null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        } else {
            val (icon, name) = when {
                item.private -> R.drawable.ic_key to "Private"
                item.kind == ClipKind.Text -> R.drawable.ic_text to "Text"
                item.kind == ClipKind.Photo -> R.drawable.ic_image to "Picture"
                item.kind == ClipKind.Video -> R.drawable.ic_video to "Video"
                else -> R.drawable.ic_file to "File"
            }
            Glyph(icon, 22.dp, colors.icon, name)
        }
    }
}

@Composable
private fun Progress(transfer: Transfer) {
    val colors = LocalColors.current
    val done = if (transfer.total > 0) (transfer.done.toFloat() / transfer.total).coerceIn(0f, 1f) else 0f
    Label(
        if (transfer.total > 0) "${sizeText(transfer.done)} of ${sizeText(transfer.total)}" else "Starting",
        inter(12f, 450), Modifier.padding(top = 3.dp), colors.muted, lines = 1,
    )
    Box(
        Modifier
            .padding(top = 4.dp)
            .fillMaxWidth()
            .height(4.dp)
            .clip(CircleShape)
            .background(colors.line),
    ) {
        Box(Modifier.fillMaxWidth(done).fillMaxHeight().clip(CircleShape).background(colors.accent))
    }
}
