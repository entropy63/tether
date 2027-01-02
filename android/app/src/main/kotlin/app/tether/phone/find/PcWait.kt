package app.tether.phone.find

import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import app.tether.phone.TetherApp
import app.tether.phone.clip.pcAddresses
import app.tether.phone.data.PcStore
import app.tether.phone.link.Network
import app.tether.phone.ui.hasLocalNetwork
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import java.util.EnumSet

/**
 * The one connection that waits for the PC's calls, for everyone who needs it: it is there from
 * the first [hold] to the last [release], and so is the watch over the network. Another PC gets a
 * loop of its own, and the one before it ends first.
 */
class PcWait(
    private val network: Network,
    /** Where sync waits, and where the camera does when it is alone. */
    private val sync: () -> RingTarget?,
    private val camera: () -> RingTarget?,
    private val later: (Long, () -> Unit) -> Unit = ::onMain,
    /** For the PC in use; `null` while none is paired. */
    private val make: (PcWait) -> RingLoop?,
) {
    enum class User { Sync, Camera }

    private val users = EnumSet.noneOf(User::class.java)
    @Volatile private var loop = make(this)

    /** Somebody needs it. */
    val held: Boolean get() = synchronized(users) { users.isNotEmpty() }

    fun holds(user: User): Boolean = synchronized(users) { user in users }

    /** Where a loop waits whose PC is at [sync], and for the camera alone at [camera]. */
    fun target(sync: () -> RingTarget? = this.sync, camera: () -> RingTarget? = this.camera): RingTarget? = when {
        holds(User.Sync) -> sync()
        holds(User.Camera) -> camera()
        else -> null
    }

    @Synchronized
    fun hold(user: User) {
        if (!synchronized(users) { users.add(user) }) return
        if (users.size == 1) {
            network.watch(::moved)
            loop?.start()
        } else if (user == User.Sync) {
            // The wait that is out says nothing yet of the pause and the downloads.
            loop?.restart()
        } else {
            loop?.poke()
        }
    }

    @Synchronized
    fun release(user: User) {
        if (!synchronized(users) { users.remove(user) }) return
        if (!held) {
            network.stopWatching()
            loop?.stop()
        } else if (target() == null) {
            // Sync also waits away from home, the camera does not.
            loop?.restart()
        }
    }

    /** The PC in use is no longer: its connection ends at once. */
    @Synchronized
    fun leave() {
        loop?.stop()
        loop = null
    }

    /** There is another, or none. */
    @Synchronized
    fun use() {
        loop?.stop()
        loop = make(this)
        if (held) loop?.start()
    }

    /** Conditions may have changed: look again without waiting out a pause. */
    fun poke() {
        loop?.poke()
    }

    fun restart() {
        loop?.restart()
    }

    fun pairingChanged() {
        loop?.pairingChanged()
    }

    private fun moved() {
        loop?.restart()
        // A Wi-Fi that has just come may not have its address yet.
        later(SETTLED_MS) { loop?.poke() }
    }

    private companion object {
        const val SETTLED_MS = 3_000L
        fun onMain(millis: Long, what: () -> Unit) {
            Handler(Looper.getMainLooper()).postDelayed(what, millis)
        }
    }
}

/** One PC, when it may be waited for. */
class PcTargets(private val app: TetherApp, private val pcs: PcStore, private val network: Network) {
    /** Changes with every new pairing; `null` without one. */
    fun stamp(): String? = if (pcs.forgotten) null else pcs.stamp()

    /** As for sync itself, except that the screen may be off: that is when a phone gets lost. */
    fun sync(): RingTarget? {
        if (!app.settings.prefs.value.sync || !hasLocalNetwork(app) || !network.online()) return null
        // On mobile data these waiting connections are only held while the screen is on.
        if (network.metered() && !app.getSystemService(PowerManager::class.java).isInteractive) return null
        return paired(home = false)
    }

    /** At home only, where the camera works at all: elsewhere nothing is asked, until the network changes. */
    fun camera(): RingTarget? {
        if (!hasLocalNetwork(app) || !network.online() || network.metered()) return null
        return paired(home = true)?.takeIf { to ->
            pcAddresses(to.record).let { it.isEmpty() || network.near(it) }
        }
    }

    private fun paired(home: Boolean): RingTarget? {
        if (pcs.forgotten) return null
        val record = pcs.record() ?: return null
        val identity = runCatching { pcs.identity() }.getOrNull() ?: return null
        return RingTarget(identity, record, home)
    }
}
