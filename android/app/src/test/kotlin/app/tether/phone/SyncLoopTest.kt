package app.tether.phone

import app.tether.phone.clip.ClipNative
import app.tether.phone.clip.ClipStore
import app.tether.phone.clip.Conditions
import app.tether.phone.clip.Pairing
import app.tether.phone.clip.SyncHost
import app.tether.phone.clip.SyncLoop
import app.tether.phone.clip.SyncStatus
import app.tether.phone.clip.Transfer
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/** The core as the loop sees it, scripted. */
private class FakeNative : ClipNative {
    @Volatile var openError: String? = null
    @Volatile var syncError: String? = null
    val opened = CopyOnWriteArrayList<Long>()
    val closed = CopyOnWriteArrayList<Long>()
    val calls = CopyOnWriteArrayList<String>()
    val news = LinkedBlockingQueue<String>()
    val downloads = ConcurrentLinkedQueue<String>()
    val uploads = ConcurrentLinkedQueue<String>()
    /** Whether the PC has connections for files; then what each step on one answers. */
    @Volatile var own = false
    val steps = LinkedBlockingQueue<String>()
    /** The same for the connection to the PC. */
    val stepsUp = LinkedBlockingQueue<String>()
    /** The items of each such step. */
    val carried = CopyOnWriteArrayList<List<String>>()
    val lanes = CopyOnWriteArrayList<Long>()
    /** Whether each sync said that pictures wait. */
    val held = CopyOnWriteArrayList<Boolean>()

    fun count(op: String) = calls.count { it == op }

    override fun open(identity: ByteArray, record: String): String {
        calls += "open"
        openError?.let { return """{"error":"$it"}""" }
        val handle = opened.size + 1L
        opened += handle
        return """{"ok":{"handle":$handle,"record":{"pc":"ab"}}}"""
    }

    override fun close(handle: Long) {
        closed += handle
    }

    override fun clipOpen(dir: String, key: ByteArray, stateFile: String) = """{"ok":{"damaged":0}}"""

    override fun clipCall(request: String): String {
        val op = JSONObject(request).getString("op")
        calls += op
        if (op == "sync") held += JSONObject(request).getBoolean("hold_pictures")
        return when (op) {
            "sync" -> syncError?.let { """{"error":"$it"}""" } ?: """{"ok":{"changed":0,"newest":null}}"""
            "wait" -> news.poll(20, TimeUnit.MILLISECONDS) ?: """{"ok":{"changes":false,"wanted":[]}}"""
            "download" -> downloads.poll() ?: """{"error":"unreachable"}"""
            "files_open" -> {
                lanes += JSONObject(request).getLong("handle")
                """{"ok":{"own":$own}}"""
            }
            "files_fetch", "files_give" -> {
                val asked = JSONObject(request)
                carried += asked.optJSONArray("items")?.let { all -> List(all.length()) { all.getJSONObject(it).getString("id") } }
                    ?: asked.getJSONArray("ids").let { all -> List(all.length(), all::getString) }
                when {
                    asked.getLong("handle") in closed -> """{"error":"unreachable"}"""
                    carried.last().isEmpty() -> """{"ok":[]}"""
                    else -> (if (op == "files_give") stepsUp else steps).poll(20, TimeUnit.MILLISECONDS) ?: """{"ok":[]}"""
                }
            }
            "upload" -> uploads.poll() ?: """{"ok":{"state":"done"}}"""
            else -> """{"ok":null}"""
        }
    }

    override fun clipAddImage(png: ByteArray, thumb: ByteArray, private: Boolean, at: Long) = """{"error":"invalid"}"""
    override fun clipImage(id: String) = ByteArray(0)
    override fun clipThumb(id: String) = ByteArray(0)
}

private class FakeHost : SyncHost {
    @Volatile var now = Conditions(
        sync = true, historyOpen = true, paired = true, localNetwork = true, online = true, interactive = true,
    )
    @Volatile var stamp = "pc 1"
    val statuses = CopyOnWriteArrayList<SyncStatus>()
    val transfers = CopyOnWriteArrayList<Pair<String, Transfer?>>()
    val downloaded = CopyOnWriteArrayList<String>()
    val notes = CopyOnWriteArrayList<String>()
    /** On mobile data. */
    @Volatile var data = false
    /** Called after each word of a transfer. */
    @Volatile var told: (Transfer?) -> Unit = {}

    override fun conditions() = now
    override fun metered() = data
    override fun pairing() = Pairing(byteArrayOf(1), """{"pc":"ab"}""", stamp)
    override fun connected(pairing: Pairing, record: String) = Unit
    override fun status(status: SyncStatus) {
        statuses += status
    }
    override fun changed() = Unit
    override fun newest(id: String) = Unit
    override fun transfer(id: String, transfer: Transfer?) {
        transfers += id to transfer
        told(transfer)
    }
    override fun downloaded(id: String) {
        downloaded += id
    }
    override fun note(line: String) {
        notes += line
    }
}

@RunWith(RobolectricTestRunner::class)
class SyncLoopTest {
    @get:Rule val folder = TemporaryFolder()
    private val native = FakeNative()
    private val host = FakeHost()
    private lateinit var loop: SyncLoop

    @Before
    fun start() {
        val store = ClipStore(folder.newFolder(), FlipBox(), native) { true }
        check(store.ensureOpen())
        loop = SyncLoop(store, host, folder.newFolder())
    }

    @After
    fun stop() = loop.stop()

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 10_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what ${host.statuses}" }
            Thread.sleep(10)
        }
    }

    private fun status() = host.statuses.lastOrNull()

    @Test
    fun opens_two_connections_and_syncs_after_each_local_copy() {
        loop.start()
        until("synced") { status() == SyncStatus.Synced }
        assertEquals(2, native.opened.size)
        val before = native.count("sync")
        loop.localChange()
        until("sent") { native.count("sync") > before }
        native.news.put("""{"ok":{"changes":true,"wanted":[]}}""")
        until("received") { native.count("sync") > before + 1 }
    }

    @Test
    fun what_waits_when_the_pc_is_left_says_nothing_more_of_its_files() {
        native.own = true
        loop.start()
        until("synced") { status() == SyncStatus.Synced }
        // The loop is held up at these two.
        val busy = List(2) { CountDownLatch(1) }
        val goOn = List(2) { CountDownLatch(1) }
        host.told = {
            val at = listOf(Transfer(1, 10), Transfer(2, 10)).indexOf(it)
            if (at >= 0) {
                busy[at].countDown()
                goOn[at].await()
            }
        }
        native.news.put(offer)
        native.steps.put("""{"ok":[${going("a", 1)}]}""")
        busy[0].await()
        // While the first is being shown, more of it comes, and another file.
        val before = native.count("files_fetch")
        native.steps.put("""{"ok":[${going("a", 2)}]}""")
        native.steps.put("""{"ok":[${going("a", 3)}]}""")
        native.news.put(offer.replace("\"a\"", "\"b\""))
        until("all wait") { native.steps.isEmpty() && native.news.isEmpty() && native.count("files_fetch") > before + 3 }
        goOn[0].countDown()
        busy[1].await()
        val worker = Thread.getAllStackTraces().keys.single { it.name == "tether-clip-sync" && it.isAlive }
        loop.leave()
        host.transfers.clear()
        goOn[1].countDown()
        worker.join(10_000)
        assertFalse(worker.isAlive)
        assertEquals(emptyList<Any>(), host.transfers.toList())
    }

    private val offer = """{"ok":{"changes":false,"wanted":[],"offered":["a"]}}"""

    @Test
    fun a_file_the_pc_sends_is_fetched_without_a_tap() {
        loop.start()
        until("synced") { status() == SyncStatus.Synced }
        native.downloads += """{"ok":{"state":"going","done":5,"total":10}}"""
        native.downloads += """{"ok":{"state":"done"}}"""
        val syncs = native.count("sync")
        native.news.put(offer)
        until("arrived") { host.downloaded == listOf("a") }
        assertTrue("the item itself comes first", native.count("sync") > syncs)
        assertEquals(listOf("a" to Transfer(0, 0), "a" to Transfer(5, 10)), host.transfers.toList())
    }

    @Test
    fun a_dropped_connection_does_not_give_up_on_a_sent_file() {
        loop.start()
        until("synced") { status() == SyncStatus.Synced }
        // With nothing queued every step finds the connection gone.
        native.news.put(offer)
        until("tried often") { native.count("download") >= 5 }
        assertTrue(host.transfers.none { it.second?.failed == true })
        native.downloads += """{"ok":{"state":"done"}}"""
        loop.poke()
        until("arrived") { host.downloaded == listOf("a") }
    }

    @Test
    fun stopping_a_sent_file_tells_the_pc() {
        loop.start()
        until("synced") { status() == SyncStatus.Synced }
        repeat(2000) { native.downloads += """{"ok":{"state":"going","done":5,"total":10}}""" }
        native.news.put(offer)
        until("going") { native.count("download") > 0 }
        loop.cancel("a")
        until("told") { native.count("refuse_offer") == 1 }
        until("gone from the list") { host.transfers.last() == ("a" to null) }
    }

    @Test
    fun another_network_brings_new_connections() {
        loop.start()
        until("synced") { status() == SyncStatus.Synced }
        loop.moved()
        until("reconnected") { native.opened.size == 4 && native.count("sync") >= 2 }
        assertEquals(listOf(1L, 2L), native.closed.sorted().take(2))
    }

    @Test
    fun says_when_pictures_have_to_wait() {
        host.data = true
        loop.start()
        until("synced") { status() == SyncStatus.Synced }
        assertTrue(native.held.last())
        host.data = false
        loop.poke()
        until("not held") { !native.held.last() }
    }

    @Test
    fun drops_the_connections_with_the_screen_and_returns_with_it() {
        loop.start()
        until("synced") { status() == SyncStatus.Synced }
        host.now = host.now.copy(interactive = false)
        loop.poke()
        until("waiting") { status() == SyncStatus.Waiting && native.closed.containsAll(listOf(1L, 2L)) }
        host.now = host.now.copy(interactive = true)
        loop.poke()
        until("synced again") { status() == SyncStatus.Synced && native.opened.size == 4 }
    }

    @Test
    fun a_pc_that_forgot_the_phone_is_left_alone_until_paired_again() {
        native.openError = "not_paired"
        loop.start()
        until("not paired") { status() == SyncStatus.NotPaired }
        loop.poke()
        loop.localChange()
        Thread.sleep(200)
        assertEquals(1, native.count("open"))
        native.openError = null
        host.stamp = "pc 2"
        loop.poke()
        until("synced") { status() == SyncStatus.Synced }
    }

    @Test
    fun the_pc_being_off_or_too_different_shows_as_such() {
        native.syncError = "off"
        loop.start()
        until("off on the PC") { status() == SyncStatus.OffOnPc }
        assertTrue("the connections stay", native.closed.isEmpty())
        native.syncError = null
        until("back") { status() == SyncStatus.Synced }
        native.syncError = "protocol"
        loop.localChange()
        until("mismatch") { status() == SyncStatus.Mismatch }
    }

    @Test
    fun what_the_pc_wants_is_sent_step_by_step() {
        native.uploads.add("""{"ok":{"state":"going","done":1,"total":2}}""")
        loop.start()
        until("synced") { status() == SyncStatus.Synced }
        native.news.put("""{"ok":{"changes":false,"wanted":["aa"]}}""")
        until("sent") { native.count("upload") == 2 }
    }

    @Test
    fun a_transfer_reports_progress_and_ends() {
        native.downloads.add("""{"ok":{"state":"going","done":1,"total":3}}""")
        native.downloads.add("""{"ok":{"state":"done"}}""")
        loop.want("aa")
        loop.start()
        until("downloaded") { host.downloaded == listOf("aa") }
        assertEquals("aa" to Transfer(1, 3), host.transfers.first())
    }

    @Test
    fun a_transfer_that_keeps_losing_the_pc_is_marked_failed_and_keeps_what_arrived() {
        loop.want("aa")
        loop.start()
        // Each lost connection is followed by a new one at once: the last had synced.
        until("failed") { host.transfers.any { it.second?.failed == true } }
        assertEquals(3, native.count("download"))
        assertEquals(0, native.count("cancel_download"))
    }

    // Files on a connection of their own.

    private fun going(id: String, done: Int) = """{"id":"$id","state":"going","done":$done,"total":10}"""
    private fun done(id: String) = """{"id":"$id","state":"done","note":"files: 1 from the PC"}"""

    private fun wants(id: String) = """{"ok":{"changes":false,"wanted":["$id"]}}"""

    @Test
    fun files_go_on_their_own_connection_beside_the_clipboard() {
        native.own = true
        loop.start()
        until("synced") { status() == SyncStatus.Synced }
        native.news.put(offer)
        loop.want("b")
        native.steps.put("""{"ok":[${going("a", 5)},${going("b", 1)}]}""")
        until("both at once") { native.carried.any { it.toSet() == setOf("a", "b") } }
        // The clipboard does not wait for them.
        val before = native.count("sync")
        loop.localChange()
        until("synced meanwhile") { native.count("sync") > before }
        native.news.put(wants("c"))
        until("up and down") { native.carried.any { it == listOf("c") } }
        native.steps.put("""{"ok":[${done("a")}]}""")
        until("one is here") { host.downloaded == listOf("a") }
        native.steps.put("""{"ok":[${done("b")}]}""")
        native.stepsUp.put("""{"ok":[${done("c")}]}""")
        until("the rest") { host.downloaded.toSet() == setOf("a", "b") && host.notes.size == 3 }
        assertEquals(2, native.lanes.size)
        assertEquals(0, native.count("download") + native.count("upload"))
        assertTrue(host.notes.contains("files: 1 from the PC"))
        assertTrue(host.transfers.contains("a" to Transfer(5, 10)))
    }

    @Test
    fun a_lost_connection_for_files_goes_on_with_a_new_one() {
        native.own = true
        loop.start()
        until("synced") { status() == SyncStatus.Synced }
        native.news.put(offer)
        native.steps.put("""{"ok":[${going("a", 5)}]}""")
        native.steps.put("""{"error":"unreachable"}""")
        until("made anew") { native.lanes.size == 2 }
        assertTrue("the clipboard's connections stay", native.closed.none { it <= 2 })
        native.steps.put("""{"ok":[${done("a")}]}""")
        until("arrived") { host.downloaded == listOf("a") }
        assertTrue(host.transfers.none { it.second?.failed == true })
    }

    @Test
    fun a_file_someone_asked_for_is_given_up_after_three_lost_connections() {
        native.own = true
        loop.start()
        until("synced") { status() == SyncStatus.Synced }
        loop.want("a")
        repeat(3) { native.steps.put("""{"error":"unreachable"}""") }
        until("failed") { host.transfers.lastOrNull() == ("a" to Transfer(0, 0, failed = true)) }
        assertEquals(3, native.lanes.size)
    }

    @Test
    fun another_network_takes_the_files_along() {
        native.own = true
        loop.start()
        until("synced") { status() == SyncStatus.Synced }
        native.news.put(offer)
        until("under way") { native.carried.isNotEmpty() }
        val first = native.lanes.single()
        loop.moved()
        until("on a new one") { native.lanes.size == 2 && first in native.closed }
        native.steps.put("""{"ok":[${done("a")}]}""")
        until("arrived") { host.downloaded == listOf("a") }
    }

    @Test
    fun a_cancelled_file_is_taken_off_and_the_rest_goes_on() {
        native.own = true
        loop.start()
        until("synced") { status() == SyncStatus.Synced }
        loop.want("a")
        loop.want("b")
        until("both") { native.carried.any { it.size == 2 } }
        loop.cancel("a")
        until("only one") { native.carried.last() == listOf("b") }
        loop.cancel("b")
        until("the core hears of it") { native.carried.last().isEmpty() }
        assertEquals(1, native.lanes.size)
        until("the list is empty") { host.transfers.last() == ("b" to null) }
    }

    @Test
    fun an_older_pc_gets_files_piece_by_piece() {
        loop.start()
        until("synced") { status() == SyncStatus.Synced }
        native.downloads += """{"ok":{"state":"going","done":1000000,"total":9000000}}"""
        native.downloads += """{"ok":{"state":"going","done":9000000,"total":9000000}}"""
        native.downloads += """{"ok":{"state":"done"}}"""
        loop.want("a")
        until("arrived") { host.downloaded == listOf("a") }
        assertEquals(1, native.lanes.size)
        assertTrue(native.lanes.single() in native.closed || native.count("files_fetch") == 0)
        until("noted") { host.notes.size == 1 }
        assertTrue(host.notes.single(), host.notes.single().startsWith("files: from the PC, 8.0 MB in "))
        // Asked once, not for every file.
        native.downloads += """{"ok":{"state":"done"}}"""
        loop.want("b")
        until("arrived too") { host.downloaded == listOf("a", "b") }
        assertEquals(1, native.lanes.size)
    }
}
