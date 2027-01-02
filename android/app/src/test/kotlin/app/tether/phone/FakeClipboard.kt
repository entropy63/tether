package app.tether.phone

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Shader
import app.tether.phone.clip.ClipAccess
import app.tether.phone.clip.CopyCheck
import app.tether.phone.clip.KeptClips
import app.tether.phone.clip.ClipContent
import app.tether.phone.clip.ClipItem
import app.tether.phone.clip.ClipKind
import app.tether.phone.clip.ClipPage
import app.tether.phone.clip.ClipTab
import app.tether.phone.clip.Opening
import app.tether.phone.clip.Clipboard
import app.tether.phone.clip.SyncStatus
import app.tether.phone.clip.TRANSFER_FOLDER
import app.tether.phone.clip.Transfer
import app.tether.phone.ui.clip.CheckResult
import app.tether.phone.ui.clip.PhoneCheck
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import java.io.ByteArrayOutputStream

/** 25 December 2026, 14:05 UTC. */
const val CLIP_NOW = 1_798_207_500_000L

private const val MINUTE = 60_000L

fun clip(
    id: String,
    preview: String,
    kind: ClipKind = ClipKind.Text,
    ago: Long = 2,
    private: Boolean = false,
    saved: Boolean = false,
    title: String? = null,
    bytes: Long = 0,
    width: Int = 0,
    height: Int = 0,
    fromPhone: Boolean = false,
    away: Boolean = false,
    hasThumb: Boolean = false,
    files: Int = if (kind == ClipKind.File || kind == ClipKind.Video) 1 else 0,
    folder: String? = TRANSFER_FOLDER.takeIf { files > 0 && !fromPhone && !away },
    from: String? = null,
) = ClipItem(
    id, kind, private, saved, title, CLIP_NOW - ago * MINUTE, if (private) "" else preview,
    width, height, files, bytes, fromPhone, away, hasThumb, folder, from,
)

/** Made-up rows like the design's. */
val SampleClips = listOf(
    clip("link", "github.com/example/tether/releases/tag/v0.2.0"),
    clip("password", "", ago = 14, private = true, fromPhone = true),
    clip(
        "shot", "", ClipKind.Photo, ago = 61, bytes = 1_258_000, width = 1080, height = 2340,
        fromPhone = true, hasThumb = true,
    ),
    clip("invoice", "invoice-december.pdf", ClipKind.File, ago = 70, bytes = 219_000, away = true),
    clip("video", "clip-0412.mp4", ClipKind.Video, ago = 1500, bytes = 14_680_000),
    clip("meeting", "Meeting moved to Thursday, 15:30 in the small room", ago = 1520, fromPhone = true),
)

val SampleSaved = listOf(
    clip("address", "12 Example Street, Sampletown", ago = 3000, saved = true, title = "Home address"),
    clip("thanks", "Thank you, I will get back to you tomorrow.", ago = 9000, saved = true),
)

val Allowed = ClipAccess(true, true, true, true, true)

class FakeClipboard(
    history: List<ClipItem> = SampleClips,
    saved: List<ClipItem> = SampleSaved,
    status: SyncStatus = SyncStatus.Synced,
    access: ClipAccess = Allowed,
    transfers: Map<String, Transfer> = emptyMap(),
) : Clipboard {
    override val revision = MutableStateFlow(0L)
    override val status = MutableStateFlow(status)
    override val transfers = MutableStateFlow(transfers)
    override val access = MutableStateFlow(access)
    override val copyCheck = MutableStateFlow(CopyCheck())

    private val tabs = mutableMapOf(ClipTab.History to history, ClipTab.Saved to saved)

    /** What the screen asked for, in order. */
    val calls = mutableListOf<String>()

    fun set(tab: ClipTab, items: List<ClipItem>) {
        tabs[tab] = items
        revision.value++
    }

    /** While there is one, a round of sync has the history: [list] waits. */
    val round = MutableStateFlow<ClipPage?>(null)

    override suspend fun meanwhile(tab: ClipTab): ClipPage? = round.value

    override suspend fun list(tab: ClipTab, query: String, limit: Int): ClipPage {
        round.first { it == null }
        val hits = tabs.getValue(tab).filter {
            query.isEmpty() || it.preview.contains(query, true) || it.title?.contains(query, true) == true
        }
        return ClipPage(hits.take(limit), hits.size)
    }

    override suspend fun content(id: String): ClipContent? = when (id) {
        "password" -> ClipContent.Text("not-a-real-password")
        else -> null
    }

    override suspend fun thumb(id: String): ByteArray {
        val bitmap = Bitmap.createBitmap(88, 88, Bitmap.Config.ARGB_8888)
        val paint = Paint().apply {
            shader = LinearGradient(0f, 0f, 88f, 88f, 0xFF6C63D8.toInt(), 0xFF2A9FC0.toInt(), Shader.TileMode.CLAMP)
        }
        Canvas(bitmap).drawRect(0f, 0f, 88f, 88f, paint)
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    override suspend fun image(id: String): ByteArray? = null

    override suspend fun copy(ids: List<String>): Boolean {
        calls += "copy ${ids.joinToString()}"
        return copies
    }

    override suspend fun pin(id: String) {
        calls += "pin $id"
    }

    override suspend fun addSaved(title: String, text: String) {
        calls += "add [$title] $text"
    }

    override suspend fun remove(id: String, tab: ClipTab) {
        calls += "remove $id ${tab.wire}"
        set(tab, tabs.getValue(tab).filter { it.id != id })
    }

    /** The histories from around the update, while they are kept. */
    var kept = KeptClips()
    /** Putting back and deleting are refused, as by a full or damaged disk. */
    var keptFails = false

    override suspend fun kept() = kept

    override suspend fun goBack(): Boolean {
        calls += "goBack"
        return !keptFails
    }

    override suspend fun deleteKept(after: Boolean): Boolean {
        calls += if (after) "deleteAfter" else "deleteCopy"
        if (keptFails) return false
        kept = if (after) kept.copy(after = null) else kept.copy(before = null)
        revision.value++
        return true
    }

    override suspend fun saveImage(id: String): Boolean {
        calls += "save $id"
        return true
    }

    /** What [open] says, the first time asked and after. */
    var copies = true

    var opening = Opening.Opened

    override suspend fun open(id: String, folder: Boolean): Opening {
        calls += if (folder) "folder $id" else "open $id"
        return if (folder && opening != Opening.Missing && opening != Opening.Failed) Opening.Folder else opening
    }

    override fun transfer(id: String) {
        calls += "transfer $id"
        transfers.value += id to Transfer(0, 0)
    }

    override fun cancelTransfer(id: String) {
        calls += "cancel $id"
        transfers.value -= id
    }

    override fun refreshAccess() {
        calls += "refresh"
    }

    override fun resumeTapped() {
        calls += "resumeTapped"
    }

    override fun allowLogs() {
        calls += "allowLogs"
    }

    override fun tryOtherWays() {
        calls += "tryOtherWays"
    }

    override fun focusLost() {}

    override fun appShown() {
        calls += "shown"
    }

    override fun setSync(on: Boolean) {
        calls += "sync $on"
    }

    override fun setPcSound(on: Boolean) {
        calls += "pcSound $on"
    }

    override fun pairingChanged() {
        calls += "pairing"
    }
}

class FakeCheck(override var available: Boolean = true) : PhoneCheck {
    val asked = mutableListOf<String>()
    private var waiting: ((CheckResult) -> Unit)? = null

    override fun ask(title: String, done: (CheckResult) -> Unit) {
        asked += title
        waiting = done
    }

    fun answer(result: CheckResult) {
        val done = checkNotNull(waiting) { "nothing was asked" }
        waiting = null
        done(result)
    }
}
