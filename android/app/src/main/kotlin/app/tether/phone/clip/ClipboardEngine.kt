package app.tether.phone.clip

import android.app.ActivityManager
import android.app.ActivityManager.RunningAppProcessInfo
import android.app.NotificationManager
import android.content.BroadcastReceiver
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.Process
import android.os.SystemClock
import android.provider.Settings
import android.webkit.MimeTypeMap
import android.widget.Toast
import androidx.core.content.edit
import androidx.core.net.toUri
import app.tether.phone.R
import app.tether.phone.TetherApp
import app.tether.phone.data.KeystoreBox
import app.tether.phone.data.PcStore
import app.tether.phone.data.SecretBox
import app.tether.phone.find.LinkRingPort
import app.tether.phone.find.RingLoop
import app.tether.phone.find.RingTarget
import app.tether.phone.find.Ringer
import app.tether.phone.link.AndroidNetwork
import app.tether.phone.link.Link
import app.tether.phone.link.NativeLink
import app.tether.phone.link.Network
import app.tether.phone.ui.hasLocalNetwork
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import java.io.File
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import java.util.Locale

/** What reading the clipboard came to. */
enum class Read {
    /** Android did not give the clip (yet). */
    Unreadable,
    /** Nothing new: empty, Tether's own, or taken before. */
    Nothing,
    /** It is being put into the history. */
    Taken,
}

/**
 * The clipboard history, what gets into it, and its sync with the PC.
 * Nothing that was copied is ever logged, nor are names, keys or log lines.
 */
class ClipboardEngine(
    private val app: TetherApp,
    box: SecretBox = KeystoreBox("tether.clipboard"),
    native: ClipNative = RealClipNative,
    /** The pairing, shared with the rest of the app. */
    private val pcs: PcStore = app.store,
    private val wifi: Network = AndroidNetwork(app),
    link: Link = NativeLink(),
    ringer: Ringer = app.ringer,
) : Clipboard {
    private val folder = File(app.noBackupFilesDir, "clip")
    private val store = ClipStore(folder, box, native) { app.settings.prefs.value.sync }
    private val files = CopiedFiles(File(folder, "files"))
    /** Where transfers arrive before they move to Download/Tether. */
    private val incoming = File(folder, "incoming")
    private val public = PublicFiles(app, File(folder, "moved.json"))
    private val pairedFile = File(folder, "pairing")
    private val intake = Intake(app, store, files)
    private val writer = ClipWriter(app)
    private val notices = Notices(app)
    private val clipboard = app.getSystemService(ClipboardManager::class.java)

    private val prefs = app.getSharedPreferences("clipboard", Context.MODE_PRIVATE)
    private val seen = Seen({ prefs.getLong(SEEN, 0) }, { stamp -> prefs.edit { putLong(SEEN, stamp) } })

    // A failure in the background never takes the app down, and is not logged: what
    // it says could hold a name or a piece of a copy.
    private val io = CoroutineScope(SupervisorJob() + Dispatchers.IO + CoroutineExceptionHandler { _, _ -> })
    private val main = Handler(Looper.getMainLooper())
    /** Changes to the history happen one after the other, in the order they were asked for. */
    private val writing = Mutex()
    // Two locks: the sync thread asks for the pairing while a big file may be moving.
    private val movingFiles = Any()
    private val pairingLock = Any()

    private val _revision = MutableStateFlow(0L)
    override val revision: StateFlow<Long> = _revision.asStateFlow()
    private val _status = MutableStateFlow(SyncStatus.NotPaired)
    override val status: StateFlow<SyncStatus> = _status.asStateFlow()
    private val _transfers = MutableStateFlow<Map<String, Transfer>>(emptyMap())
    override val transfers: StateFlow<Map<String, Transfer>> = _transfers.asStateFlow()
    private val _access = MutableStateFlow(ClipAccess(false, false, false, false, false))
    override val access: StateFlow<ClipAccess> = _access.asStateFlow()

    private val loop = SyncLoop(store, Host(), incoming)
    /** Waits to be called for "Find my phone", for as long as the service runs. */
    private val rings = RingLoop(
        LinkRingPort(link),
        target = ::ringTarget,
        stamp = ::ringStamp,
        seen = { ringer.seen },
        ring = { ringer.ring(it) },
    )

    // The service's life and the log access, all on the main thread.
    private var serving = false
    private var cleanedAt: Long? = null
    private val watcher = LogWatcher(::onLogLine, ::onWatcherEnd)
    private var restarts = 0
    @Volatile private var flowing = false
    private var checking = false
    private var lastAttempt = 0L
    private var lastAttemptInFront = false
    private val gate = LaunchGate()
    /** Until then, one denial line is the echo of a clip Tether has just set itself. */
    @Volatile private var ownWriteUntil = 0L

    private val listener = ClipboardManager.OnPrimaryClipChangedListener {
        // Android calls this only while the app may read, or not at all.
        readClipboard(explicit = false)
    }

    private val screen = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            loop.poke()
            rings.poke()
            // The service may run for weeks without the app being opened.
            tidy()
        }
    }

    init {
        // Registered for as long as the app runs: in the background Android does not call
        // it, but its refusal is the log line that the watcher looks for.
        main.post { clipboard.addPrimaryClipChangedListener(listener) }
        app.scope.launch {
            app.repository.ui.map { it.phase to it.pcName }.distinctUntilChanged().collect { pairingChanged() }
        }
        refreshAccess()
    }

    // The history, for the screens.

    /** [otherwise] when the history is not open, or the disk fails. */
    private suspend fun <T> history(otherwise: T, work: () -> T): T = withContext(Dispatchers.IO) {
        if (store.ensureOpen()) runCatching(work).getOrDefault(otherwise) else otherwise
    }

    /** A change by the person: everyone hears of it, and it goes to the PC. */
    private suspend fun change(work: () -> Unit) = writing.withLock {
        history(Unit) {
            work()
            changedHere()
        }
    }

    private fun changedHere() {
        bump()
        loop.localChange()
    }

    private fun bump() = _revision.update { it + 1 }

    override suspend fun list(tab: ClipTab, query: String, limit: Int) =
        history(ClipPage(emptyList(), 0)) { store.list(tab, query, limit) }

    override suspend fun content(id: String): ClipContent? = history(null) {
        when (val content = store.content(id)) {
            is ClipContent.Files -> ClipContent.Files(content.paths.map { public.lookUp(it)?.path ?: it })
            else -> content
        }
    }

    override suspend fun thumb(id: String) = history(null) { store.thumb(id) }

    override suspend fun image(id: String) = history(null) { store.image(id) }

    override suspend fun copy(ids: List<String>) = history(false) {
        val found = ids.mapNotNull { id ->
            val item = store.item(id) ?: return@mapNotNull null
            store.content(id)?.let { item to it }
        }
        val private = found.any { it.first.private }
        val texts = found.mapNotNull { (it.second as? ClipContent.Text)?.text }
        val clip = if (texts.isNotEmpty()) {
            writer.clear()
            writer.text(texts.joinToString("\n"), private)
        } else {
            writer.clear()
            val uris = found.flatMap { (item, content) -> urisOf(item.id, content) }
            if (uris.isEmpty()) null else writer.uris(uris.map { it.first }, uris.map { it.second }, private)
        }
        clip != null && writeClipboard(clip)
    }

    /** Received from the PC and not moved on: `incoming/<item>/<name>`. */
    private fun downloaded(file: File) = file.parentFile?.parentFile == incoming

    /** The pictures and files of an item as URIs that other apps may read. */
    private fun urisOf(id: String, content: ClipContent): List<Pair<Uri, String>> = when (content) {
        is ClipContent.Image -> listOfNotNull(store.image(id)?.let { writer.picture(it, id) to "image/png" })
        is ClipContent.Files -> content.paths.mapNotNull { path ->
            val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(File(path).extension.lowercase())
                ?: "application/octet-stream"
            val moved = public.lookUp(path)
            val file = File(path)
            val uri = when {
                moved != null -> moved.uri.toUri()
                // Only the app's own copies are ever handed out.
                (files.holds(path) || downloaded(file)) && file.isFile ->
                    runCatching { writer.share(file, id) }.getOrNull()
                else -> null
            }
            uri?.let { it to type }
        }
        is ClipContent.Text -> emptyList()
    }

    private fun writeClipboard(clip: ClipData): Boolean {
        // In the background the system refuses our own listener too, and logs that.
        if (!inFront()) ownWriteUntil = SystemClock.elapsedRealtime() + ECHO_MS
        return writer.set(clip)
    }

    override suspend fun pin(id: String) = change { store.pin(id) }

    override suspend fun addSaved(title: String, text: String) = change { store.addSaved(title, text) }

    override suspend fun remove(id: String, tab: ClipTab) = change {
        store.remove(id, tab)
        sweep()
    }

    override suspend fun saveImage(id: String) = history(false) {
        val png = store.image(id) ?: return@history false
        val stamp = DateTimeFormatter.ofPattern("yyyyMMdd-HHmmss", Locale.ROOT).format(LocalDateTime.now())
        public.toPictures(png, "Tether-$stamp.png")
    }

    // Transfers.

    override fun transfer(id: String) {
        io.launch {
            if (!store.ensureOpen()) return@launch
            val item = store.item(id) ?: return@launch
            if (!item.away) {
                // It is here already; the move to Downloads may have failed.
                finishDownload(id)
                return@launch
            }
            _transfers.update { it + (id to Transfer(0, item.fileBytes)) }
            if (!app.settings.prefs.value.sync || paired() == null) {
                _transfers.update { it + (id to Transfer(0, item.fileBytes, failed = true)) }
                return@launch
            }
            loop.want(id)
            main.post(::ensureService)
        }
    }

    override fun cancelTransfer(id: String) {
        _transfers.update { it - id }
        loop.cancel(id)
        if (!loop.running()) io.launch { if (store.ensureOpen()) store.cancelDownload(id, File(incoming, id)) }
    }

    private fun finishDownload(id: String) = synchronized(movingFiles) {
        // A full phone can throw here as well as answer no.
        val moved = runCatching {
            val content = store.content(id)
            content !is ClipContent.Files ||
                content.paths.map(::File).filter { downloaded(it) && it.isFile }
                    .map(public::toDownloads)
                    .all { it }
        }.getOrDefault(false)
        _transfers.update { if (moved) it - id else it + (id to Transfer(0, 0, failed = true)) }
        bump()
    }

    private var movesResumed = false

    /** Once per run: what arrived but was not moved on, because the app was closed or the phone full. */
    private fun resumeMoves() {
        if (movesResumed) return
        movesResumed = true
        io.launch {
            if (!store.ensureOpen()) return@launch
            incoming.listFiles().orEmpty()
                .filter { folder -> folder.walk().any { it.isFile } }
                // One still on the PC is half a download, and goes on when asked for.
                .filter { folder -> store.item(folder.name)?.away == false }
                .forEach { finishDownload(it.name) }
        }
    }

    private fun failTransfers() = _transfers.update { all -> all.mapValues { it.value.copy(failed = true) } }

    // Capture.

    /**
     * Read the clipboard now; only works while a window of the app has the focus.
     * [explicit] is the person asking to send it, even if it was taken before.
     * [release] is called once the window is no longer needed, if [Read.Taken].
     */
    fun readClipboard(explicit: Boolean, release: () -> Unit = {}): Read {
        val clip = runCatching { clipboard.primaryClip }.getOrNull() ?: return Read.Unreadable
        val parts = Reading.parts(clip, intake::mayRead) ?: return Read.Nothing.also {
            if (explicit) loop.poke()
        }
        if (!seen.take(clip) && !explicit) return Read.Nothing
        // Someone else's clip has taken the place of anything Tether had put there.
        writer.clear()
        // Sending on purpose makes it the newest copy; found by itself, it keeps its own time.
        val at = if (explicit) 0 else clip.description.timestamp
        keep(parts, announce = explicit, release = release, at = at)
        return Read.Taken
    }

    /** What another app shared to Tether; `false` if there is nothing in it to keep. */
    fun share(intent: Intent, release: () -> Unit): Boolean {
        // Another app's intent may hold anything.
        val parts = runCatching { Reading.parts(intent, intake::mayRead) }.getOrNull() ?: return false
        keep(parts, announce = true, release = release)
        return true
    }

    private fun keep(parts: Parts, announce: Boolean, release: () -> Unit, at: Long = 0): Job = io.launch {
        val opened = try {
            intake.open(parts)
        } finally {
            main.post(release)
        }
        val message = writing.withLock {
            if (!store.ensureOpen()) {
                seen.forget()
                R.string.clip_status_locked
            } else {
                when (intake.keep(opened, at)) {
                    Kept.Added -> R.string.clip_added.also { changedHere() }
                    Kept.TooBig -> R.string.clip_too_big
                    Kept.Failed -> R.string.clip_unreadable.also { seen.forget() }
                }
            }
        }
        if (announce) say(message)
    }

    fun say(message: Int) {
        main.post { Toast.makeText(app, message, Toast.LENGTH_SHORT).show() }
    }

    // Access and the log watcher.

    private fun readLogsGranted() =
        app.checkSelfPermission(READ_LOGS) == PackageManager.PERMISSION_GRANTED

    override fun refreshAccess() {
        val granted = readLogsGranted()
        _access.value = ClipAccess(
            readLogsGranted = granted,
            logsFlowing = granted && flowing,
            overlay = Settings.canDrawOverlays(app),
            batteryExempt = app.getSystemService(PowerManager::class.java)
                .isIgnoringBatteryOptimizations(app.packageName),
            notifications = app.getSystemService(NotificationManager::class.java).areNotificationsEnabled(),
        )
    }

    private fun inFront(): Boolean {
        val process = RunningAppProcessInfo()
        ActivityManager.getMyMemoryState(process)
        return process.importance == RunningAppProcessInfo.IMPORTANCE_FOREGROUND
    }

    /** Start the watcher afresh. Android asks about log access only if the app is in front. */
    private fun startWatching(inFront: Boolean) {
        if (!readLogsGranted()) return
        watcher.stop()
        flowing = false
        watcher.start()
        lastAttempt = SystemClock.elapsedRealtime()
        lastAttemptInFront = inFront
        checkLogs()
    }

    private fun checkLogs() {
        if (checking) return
        checking = true
        io.launch {
            delay(CHECK_AFTER_MS)
            val reach = LogWatcher.logsReachUs(Process.myUid())
            main.post {
                checking = false
                if (!serving) return@post
                flowing = flowing || reach
                if (flowing) notices.cancelResume() else notices.resume()
                refreshAccess()
            }
        }
    }

    private fun onWatcherEnd() {
        main.postDelayed({
            if (serving && !watcher.running && restarts < MOST_RESTARTS) {
                restarts++
                startWatching(inFront())
            }
        }, RESTART_AFTER_MS)
    }

    /** The app is in front: start a watcher that is gone, or ask again for the logs. */
    private fun retryLogs() {
        restarts = 0
        if (checking || !readLogsGranted()) return
        if (!watcher.running) return startWatching(true)
        if (flowing) return
        // Android remembers an answer for a minute, so asking again sooner brings nothing.
        val stale = SystemClock.elapsedRealtime() - lastAttempt > ASK_AGAIN_MS
        if (!lastAttemptInFront || stale) startWatching(true) else checkLogs()
    }

    private fun onLogLine(line: String) {
        if (!isClipboardDenial(line, app.packageName)) return
        main.post(::denied)
    }

    private fun denied() {
        if (!serving) return
        if (!flowing) {
            flowing = true
            notices.cancelResume()
            refreshAccess()
        }
        val now = SystemClock.elapsedRealtime()
        if (now < ownWriteUntil) {
            ownWriteUntil = 0
            return
        }
        if (!Settings.canDrawOverlays(app)) return
        gate.ask(now)?.let { main.postDelayed(::openReader, it) }
    }

    private fun openReader() {
        if (serving) runCatching { app.startActivity(ReaderActivity.intent(app, explicit = false)) }
    }

    // The service: sync and background capture live exactly as long as it does.

    fun ensureService() {
        if (!serving && app.settings.prefs.value.sync) ClipService.start(app)
    }

    fun serviceNotification() = notices.service(_status.value)

    fun serviceStarted() {
        if (serving) return
        serving = true
        resumeMoves()
        val filter = IntentFilter().apply {
            addAction(Intent.ACTION_SCREEN_ON)
            addAction(Intent.ACTION_SCREEN_OFF)
            addAction(Intent.ACTION_USER_PRESENT)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            app.registerReceiver(screen, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            app.registerReceiver(screen, filter)
        }
        wifi.watch {
            loop.poke()
            rings.restart()
        }
        loop.start()
        rings.start()
        startWatching(inFront())
        tidy()
    }

    fun serviceStopped() {
        if (!serving) return
        serving = false
        app.unregisterReceiver(screen)
        wifi.stopWatching()
        loop.stop()
        rings.stop()
        watcher.stop()
        flowing = false
        notices.cancelResume()
        failTransfers()
        refreshAccess()
        refreshStatus()
    }

    override fun appShown() {
        refreshAccess()
        resumeMoves()
        if (app.settings.prefs.value.sync) {
            if (serving) {
                retryLogs()
                // Notifications may have been allowed since.
                notices.update(_status.value)
            } else {
                ensureService()
            }
        }
        readClipboard(explicit = false)
        loop.poke()
        rings.poke()
        refreshStatus()
        tidy()
    }

    override fun setSync(on: Boolean) {
        // Started at once, so that it is queued ahead of any copy made after the switch.
        io.launch(start = CoroutineStart.UNDISPATCHED) {
            writing.withLock { history(Unit) { store.setSharing(on) } }
        }
        if (on) {
            ensureService()
        } else if (serving) {
            // One that is only just starting sees the switch and stops by itself.
            app.stopService(Intent(app, ClipService::class.java))
        }
        refreshStatus()
    }

    override fun pairingChanged() {
        io.launch {
            paired()
            loop.poke()
            rings.pairingChanged()
        }
        refreshStatus()
    }

    /** What to show while the loop is not running; it says the rest itself. */
    private fun refreshStatus() {
        io.launch {
            val now = when {
                !app.settings.prefs.value.sync -> SyncStatus.Off
                !store.ensureOpen() -> SyncStatus.Locked
                pcs.record() == null || pcs.forgotten -> SyncStatus.NotPaired
                !hasLocalNetwork(app) -> SyncStatus.NoLocalNetwork
                else -> SyncStatus.Waiting
            }
            if (!loop.running()) _status.value = now
        }
    }

    // Pairing.

    /**
     * Which pairing this is: the PC and when it was paired. When it is not the one the
     * history last synced with, what sync remembered is forgotten.
     */
    private fun pairingStamp(record: String?): String = synchronized(pairingLock) {
        val stamp = record?.let {
            val pc = runCatching { Json.parseToJsonElement(it).jsonObject["pc"].toString() }.getOrNull()
            "$pc ${pcs.pairedAt()}"
        }.orEmpty()
        val before = runCatching { pairedFile.readText() }.getOrDefault("")
        if (stamp != before && store.ensureOpen() && store.forget()) {
            _transfers.value = emptyMap()
            runCatching { pairedFile.writeText(stamp) }
        }
        stamp
    }

    private fun paired(): Pairing? {
        val record = pcs.record()
        val stamp = pairingStamp(record)
        if (record == null || pcs.forgotten) return null
        val identity = runCatching { pcs.identity() }.getOrNull() ?: return null
        return Pairing(identity, record, stamp)
    }

    // Find my phone.

    private fun ringStamp(): String? {
        val record = pcs.record() ?: return null
        if (pcs.forgotten) return null
        val pc = runCatching { Json.parseToJsonElement(record).jsonObject["pc"].toString() }.getOrNull()
        return "$pc ${pcs.pairedAt()}"
    }

    /** As for sync, except that the screen may be off: that is when a phone gets lost. */
    private fun ringTarget(): RingTarget? {
        if (!app.settings.prefs.value.sync || !hasLocalNetwork(app) || !(wifi.useWifi() && atHome())) return null
        if (pcs.forgotten) return null
        val record = pcs.record() ?: return null
        val identity = runCatching { pcs.identity() }.getOrNull() ?: return null
        return RingTarget(identity, record)
    }

    /**
     * With Tether closed, only the network the PC was last reached on will do: on
     * any other Wi-Fi the service neither calls out nor looks for the PC.
     */
    private fun atHome(): Boolean {
        if (inFront()) return true
        val addresses = pcs.record()?.let(::pcAddresses)
        return addresses.isNullOrEmpty() || wifi.near(addresses)
    }

    // Housekeeping.

    /** Old items and copies of files nothing points to any more; a few times a day is plenty. */
    private fun tidy() {
        val now = SystemClock.elapsedRealtime()
        if (cleanedAt?.let { now - it < TIDY_EVERY_MS } == true) return
        cleanedAt = now
        io.launch {
            writing.withLock {
                if (!store.ensureOpen()) return@withLock
                store.clean()
                sweep()
                bump()
            }
        }
    }

    private fun sweep() {
        writer.keepOnly { store.item(it) != null }
        val used = store.usedPaths() ?: return
        public.prune(used)
        files.sweep(used)
        // A half-received file waits a day for its transfer to go on.
        CopiedFiles(incoming).sweep(used, settle = 24 * 60 * 60_000L)
    }

    private inner class Host : SyncHost {
        override fun conditions() = Conditions(
            sync = app.settings.prefs.value.sync,
            historyOpen = store.ensureOpen(),
            paired = pcs.record() != null && !pcs.forgotten,
            localNetwork = hasLocalNetwork(app),
            wifi = wifi.useWifi() && atHome(),
            interactive = app.getSystemService(PowerManager::class.java).isInteractive,
        )

        override fun pairing() = paired()

        override fun connected(pairing: Pairing, record: String) {
            // Not over a pairing made meanwhile.
            if (pairingStamp(pcs.record()) == pairing.stamp) pcs.saveRecord(record)
        }

        override fun status(status: SyncStatus) {
            main.post {
                if (!serving) return@post
                _status.value = status
                notices.update(status)
            }
        }

        override fun changed() {
            bump()
            // What the PC deleted goes from the unencrypted copies as well.
            io.launch { writing.withLock { if (store.ensureOpen()) sweep() } }
        }

        override fun newest(id: String) {
            if (!app.settings.prefs.value.sync) return
            val private = store.item(id)?.private ?: return
            val clip = when (val content = store.content(id)) {
                is ClipContent.Text -> {
                    writer.clear()
                    writer.text(content.text, private)
                }
                is ClipContent.Image -> {
                    writer.clear()
                    val uris = urisOf(id, content)
                    if (uris.isEmpty()) return
                    writer.uris(uris.map { it.first }, uris.map { it.second }, private)
                }
                else -> return
            }
            writeClipboard(clip)
        }

        override fun transfer(id: String, transfer: Transfer?) {
            // One the person has just cancelled does not come back.
            _transfers.update {
                when {
                    transfer == null -> it - id
                    // A failure keeps the figures it had got to.
                    id in it -> it + (id to if (transfer.failed) it.getValue(id).copy(failed = true) else transfer)
                    else -> it
                }
            }
        }

        // Off the sync thread: moving a big file takes a while.
        override fun downloaded(id: String) {
            io.launch { finishDownload(id) }
        }
    }

    private companion object {
        // The name is only a string; the constant is hidden from apps.
        const val READ_LOGS = "android.permission.READ_LOGS"
        const val SEEN = "seen"
        const val ECHO_MS = 2_000L
        const val CHECK_AFTER_MS = 800L
        const val ASK_AGAIN_MS = 65_000L
        const val RESTART_AFTER_MS = 10_000L
        const val MOST_RESTARTS = 3
        const val TIDY_EVERY_MS = 6 * 60 * 60_000L
    }
}
