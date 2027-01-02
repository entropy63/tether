package app.tether.phone

import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import app.tether.phone.clip.ClipNative
import app.tether.phone.data.PcEntry
import app.tether.phone.data.PcStore
import app.tether.phone.link.Link
import app.tether.phone.link.NativeLink
import app.tether.phone.link.PcState
import java.io.File
import kotlinx.coroutines.launch
import org.json.JSONObject
import org.robolectric.Shadows.shadowOf
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import java.lang.reflect.Proxy
import java.util.Base64

/** The id a PC has in the list: of its fingerprint, as its record holds it. */
fun recordOf(finger: String, name: String = "My-PC") = """{"pc":"$finger","name":"$name"}"""

/** The code a PC shows, as far as the phone reads it. */
fun codeOf(finger: String) =
    "tether1:" + Base64.getUrlEncoder().withoutPadding().encodeToString("""{"f":"$finger"}""".toByteArray())

/**
 * Several pretend PCs at the end of the app's connections, by the fingerprint in their record. They note
 * who was called and what was asked, and hold every wait until something is to be told or the connection is shut.
 */
class PretendPcs {
    class Talk(val pc: String, val key: String) {
        val asked: MutableSet<String> = ConcurrentHashMap.newKeySet()
    }

    /** "open ab", "run ab {...}", "shut ab", in the order they came. */
    val said = CopyOnWriteArrayList<String>()
    private val lock = Object()
    private val open = LinkedHashMap<Long, Talk>()
    private var handles = 0L
    private var over = false
    private val states = ConcurrentHashMap<String, PcState>()
    private val rings = ConcurrentHashMap<String, Long>()
    private val actions = ConcurrentHashMap<String, String>()
    /** A PC named here takes its time with this call, until it is no longer named. */
    private val slow: MutableSet<String> = ConcurrentHashMap.newKeySet()

    fun state(pc: String): PcState = states[pc] ?: PcState(volume = 10, phoneAudioPaused = false, audioWatch = true)

    fun says(pc: String, state: PcState) {
        states[pc] = state
    }

    /** What is open now, by PC. */
    fun talks(): List<Talk> = synchronized(lock) { open.values.toList() }
    fun count(pc: String) = talks().count { it.pc == pc }

    fun holdUp(pc: String, call: String) = slow.add("$call $pc")
    fun goOn(pc: String, call: String) = synchronized(lock) {
        slow.remove("$call $pc")
        lock.notifyAll()
    }

    /** The PC looks for this phone. */
    fun rings(pc: String, number: Long) = synchronized(lock) {
        rings[pc] = number
        lock.notifyAll()
    }

    /** The PC wants something of this phone's sound, once. */
    fun sound(pc: String, action: String) = synchronized(lock) {
        actions[pc] = action
        lock.notifyAll()
    }

    fun end() = synchronized(lock) {
        over = true
        slow.clear()
        lock.notifyAll()
    }

    private fun make(identity: ByteArray, record: String): String {
        val pc = JSONObject(record).getString("pc")
        said += "open $pc"
        held("open", pc) { true }
        val handle = synchronized(lock) { (++handles).also { open[it] = Talk(pc, String(identity)) } }
        return """{"ok":{"handle":$handle,"record":$record}}"""
    }

    private fun shut(handle: Long) = synchronized(lock) {
        open.remove(handle)?.let { said += "shut ${it.pc}" }
        lock.notifyAll()
    }

    /** Waits while the PC is slow, and then until [due] or the connection is gone. */
    private fun held(call: String, pc: String, handle: Long? = null, due: () -> Boolean) = synchronized(lock) {
        fun going() = !over && (handle == null || handle in open)
        while (going() && ("$call $pc" in slow || !due())) lock.wait()
        going()
    }

    private fun on(handle: Long, call: String, due: (String) -> Boolean = { true }, answer: (String) -> String): String {
        val talk = synchronized(lock) { open[handle] } ?: return GONE
        talk.asked += call
        return if (held(call, talk.pc, handle) { due(talk.pc) }) answer(talk.pc) else GONE
    }

    private fun stateOf(pc: String) = """{"ok":${JSONObject(state(pc).toJson()).put("phone_sound", true)}}"""

    private fun ringing(handle: Long, call: String, secs: Int, seen: Long) =
        on(handle, call, { secs == 0 || rings[it].let { one -> one != null && one != seen } }) {
            """{"ok":{"ring":${rings[it]},"paused":null}}"""
        }

    val link = Proxy.newProxyInstance(Link::class.java.classLoader, arrayOf(Link::class.java)) { _, call, args ->
        fun handle() = args!![0] as Long
        when (call.name) {
            "newIdentity" -> "key ${synchronized(lock) { ++handles }}".toByteArray()
            "open", "openHome", "dial" -> make(args!![0] as ByteArray, args[1] as String)
            "pair" -> {
                val finger = JSONObject(String(Base64.getUrlDecoder().decode((args!![1] as String).removePrefix("tether1:")))).getString("f")
                said += "pair $finger"
                held("pair", finger) { true }
                """{"ok":${recordOf(finger, "PC $finger")}}"""
            }
            "state" -> on(handle(), "state", answer = ::stateOf)
            "run" -> on(handle(), "run") { pc ->
                said += "run $pc ${args!![1]}"
                stateOf(pc)
            }
            "waitRing" -> ringing(handle(), "ring", args!![1] as Int, args[2] as Long)
            "waitWatching" -> ringing(handle(), "ring", args!![1] as Int, args[2] as Long)
            "waitAll" -> ringing(handle(), "ring", args!![1] as Int, args[2] as Long)
            "mediaReport" -> on(handle(), "report") { """{"ok":null}""" }
            "mediaWait" -> on(handle(), "sound", { actions.containsKey(it) }) { """{"ok":[${actions.remove(it)}]}""" }
            "cameraSide", "cameraNo" -> on(handle(), call.name) { pc ->
                said += "${call.name} $pc ${args!![1]}"
                stateOf(pc)
            }
            "wake" -> """{"ok":null}""".also { said += "wake ${JSONObject(args!![0] as String).getString("pc")}" }
            "close", "cut" -> shut(handle())
            "appIcons", "apps", "stats", "input", "mixerWait" -> GONE
            "songPicture", "screenNext" -> ByteArray(0)
            "toString" -> "PretendPcs"
            "hashCode" -> 7
            "equals" -> false
            else -> if (call.returnType == String::class.java) GONE else null
        }
    } as Link

    /** The clipboard's half of the core, without a history. Its connections are the same PCs'. */
    val clip = Proxy.newProxyInstance(ClipNative::class.java.classLoader, arrayOf(ClipNative::class.java)) { _, call, args ->
        when (call.name) {
            "open" -> make(args!![0] as ByteArray, args[1] as String)
            "close" -> shut(args!![0] as Long)
            "clipOpen" -> """{"ok":{"damaged":0}}"""
            "clipCall" -> {
                val ask = JSONObject(args!![0] as String)
                when (ask.getString("op")) {
                    "sync" -> on(ask.getLong("handle"), "sync") {
                        said += "sync $it"
                        """{"ok":{"changed":0,"newest":null}}"""
                    }
                    "wait" -> on(ask.getLong("handle"), "news", { false }) { GONE }
                    "forget" -> """{"ok":null}""".also { said += "forget" }
                    "list" -> """{"ok":{"items":[],"total":0}}"""
                    else -> """{"ok":null}"""
                }
            }
            "clipImage", "clipThumb" -> ByteArray(0)
            "toString" -> "PretendPcs"
            "hashCode" -> 7
            else -> GONE
        }
    } as ClipNative

    private companion object {
        const val GONE = """{"error":"unreachable"}"""
    }
}

/** A Wi-Fi that can do what a Wi-Fi can, and leave to use it: Robolectric's own has no abilities. */
fun TetherApp.atHome() {
    val wires = getSystemService(ConnectivityManager::class.java)
    val able = NetworkCapabilities().also {
        shadowOf(it).addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
        shadowOf(it).addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
        shadowOf(it).addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
    }
    wires.activeNetwork?.let { shadowOf(wires).setNetworkCapabilities(it, able) }
    shadowOf(this).grantPermissions("android.permission.ACCESS_LOCAL_NETWORK")
}

/** Instead of what the app would make by itself. Before anything has used it. */
fun TetherApp.put(what: String, value: Any) =
    TetherApp::class.java.getDeclaredField("$what\$delegate").apply { isAccessible = true }.set(this, lazyOf(value))

/** As the app's own, but that every PC says yes to being paired. */
private object Agreeing : Link by NativeLink() {
    override fun newIdentity() = byteArrayOf(1, 2, 3)
    override fun pair(identity: ByteArray, qr: String, phoneName: String) =
        """{"ok":${recordOf(JSONObject(String(Base64.getUrlDecoder().decode(qr.removePrefix("tether1:")))).getString("f"))}}"""
}

/**
 * Paired with this one PC, as if that had been so for long, with [core] at the end of its connections.
 * Before anything has asked for the PCs. Without an [identity] there is no key to connect with.
 */
fun TetherApp.pairedWith(record: String = recordOf("ab"), core: Link = Agreeing, identity: ByteArray? = null) {
    PcStore(File(noBackupFilesDir, PcEntry.FIRST), FlipBox()).run {
        identity?.let(::saveIdentity)
        savePaired(record)
    }
    put("pcs", Pcs(this, FlipBox(), core))
}

/** The PC of this fingerprint says yes to this phone. Until then the one in use stays. */
fun TetherApp.pairsWith(finger: String) {
    atHome()
    scope.launch { pcs.pair(codeOf(finger), "Test phone") }
}

// Of the PC in use.
val TetherApp.store get() = pcs.current.value!!.store
val TetherApp.repository get() = pcs.current.value!!.repository
fun TetherApp.removePc() = removePc(pcs.current.value!!)
