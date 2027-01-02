package app.tether.phone.clip

import android.net.Uri
import kotlinx.coroutines.flow.StateFlow

/**
 * The clipboard as the screens use it. The real one is [ClipboardEngine]; tests use
 * a stand-in. Every suspend call does its work off the main thread.
 */
interface Clipboard {
    /** Goes up whenever the history may have changed: read the list again. */
    val revision: StateFlow<Long>
    val status: StateFlow<SyncStatus>
    /** By item id. An item leaves the map when its transfer is finished. */
    val transfers: StateFlow<Map<String, Transfer>>
    val access: StateFlow<ClipAccess>
    val copyCheck: StateFlow<CopyCheck>

    suspend fun list(tab: ClipTab, query: String, limit: Int): ClipPage
    /** What there is to show while [list] waits for a round of sync to end; `null` when none runs. */
    suspend fun meanwhile(tab: ClipTab): ClipPage?
    /** `null` if the content is not on this phone or the item is gone. */
    suspend fun content(id: String): ClipContent?
    /** Small PNG of a picture, or `null`. */
    suspend fun thumb(id: String): ByteArray?
    /** The full PNG of a picture, or `null`. */
    suspend fun image(id: String): ByteArray?

    /** Put items on the phone's clipboard; several texts are joined with newlines. */
    suspend fun copy(ids: List<String>): Boolean
    /** Keep a text in Saved. */
    suspend fun pin(id: String)
    suspend fun addSaved(title: String, text: String)
    suspend fun remove(id: String, tab: ClipTab)
    /** Save a picture to the phone's gallery (Pictures/Tether). */
    suspend fun saveImage(id: String): Boolean
    /** Open a transferred file, or with [folder] show the folder it is in. */
    suspend fun open(id: String, folder: Boolean = false): Opening

    /** Fetch an item's content from the PC; files land in the folder chosen in Settings. */
    fun transfer(id: String)
    fun cancelTransfer(id: String)

    /** Files from the PC are saved there from now on. */
    suspend fun saveIn(where: SaveIn) {}
    /** ...or in the folder that Android's chooser gave; `false` if nothing can be saved there. */
    suspend fun saveIn(tree: Uri): Boolean = false
    /** Whether the chosen folder can be reached now. */
    suspend fun folderReachable(): Boolean = true

    /** The histories from around the update that are still there. */
    suspend fun kept(): KeptClips = KeptClips()
    /** Put the one from before the update back in the place of this history. */
    suspend fun goBack(): Boolean = false
    /** Delete one of them before its time: it still holds what was deleted since. */
    suspend fun deleteKept(after: Boolean): Boolean = false

    /** Look at [access] again, for example after returning from Android's settings. */
    fun refreshAccess()
    /** The app is on screen: a good moment to read the clipboard and ask for log access. */
    fun appShown()
    /** The person asks for log access: a new reader and a new question, at once. */
    fun allowLogs()
    /** "Tap to resume" was tapped: ask for the log if it is not being read. */
    fun resumeTapped()
    /** Ask in each other way in turn. */
    fun tryOtherWays()
    /** A window came over the app, which Android's question about the log would. */
    fun focusLost()
    /** Whether sync may run changed: its switch, or Tether was stopped in the background or turned on again. */
    fun setSync(on: Boolean)
    /** The switch that lets the PC control this phone's sound changed. */
    fun setPcSound(on: Boolean)
    /** The person let the PC show this phone's song, or no longer. */
    fun songChanged() {}
    /** The switch for the notice about finished downloads changed. */
    fun tellDownloadsChanged() {}
    /** The paired PC changed or was removed. */
    fun pairingChanged()

    /** The PC in use is no longer: its connections end at once. */
    fun leave() {}

    /** There is another, or none. The history stays the same one. */
    fun use() {}

    /** The network or the way to the PC changed: connect afresh. */
    fun networkChanged() {}

    /** Sync's notification was cleared by the person. */
    fun noticeCleared() {}
    /** Its button Hide. */
    fun hideNotice() {}
}
