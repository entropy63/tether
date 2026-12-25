package app.tether.phone.clip

import app.tether.phone.TetherApp
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/** Placeholder until the engine is written. */
class ClipboardEngine(@Suppress("unused") private val app: TetherApp) : Clipboard {
    override val revision: StateFlow<Long> = MutableStateFlow(0L)
    override val status: StateFlow<SyncStatus> = MutableStateFlow(SyncStatus.NotPaired)
    override val transfers: StateFlow<Map<String, Transfer>> = MutableStateFlow(emptyMap())
    override val access: StateFlow<ClipAccess> =
        MutableStateFlow(ClipAccess(false, false, false, false, false))

    override suspend fun list(tab: ClipTab, query: String, limit: Int) = ClipPage(emptyList(), 0)
    override suspend fun content(id: String): ClipContent? = null
    override suspend fun thumb(id: String): ByteArray? = null
    override suspend fun image(id: String): ByteArray? = null
    override suspend fun copy(ids: List<String>) = false
    override suspend fun pin(id: String) = Unit
    override suspend fun addSaved(title: String, text: String) = Unit
    override suspend fun remove(id: String, tab: ClipTab) = Unit
    override suspend fun saveImage(id: String) = false
    override fun transfer(id: String) = Unit
    override fun cancelTransfer(id: String) = Unit
    override fun refreshAccess() = Unit
    override fun appShown() = Unit
    override fun setSync(on: Boolean) = Unit
    override fun pairingChanged() = Unit
}
