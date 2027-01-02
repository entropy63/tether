package app.tether.phone.clip

import app.tether.phone.Pc
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.drop
import android.app.KeyguardManager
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
import android.util.Log
import android.webkit.MimeTypeMap
import android.widget.Toast
import androidx.core.content.edit
import androidx.core.net.toUri
import app.tether.phone.R
import app.tether.phone.TetherApp
import app.tether.phone.data.KeystoreBox
import app.tether.phone.data.PcStore
import app.tether.phone.data.SecretBox
import app.tether.phone.find.PcTargets
import app.tether.phone.find.PcWait
import app.tether.phone.link.AndroidNetwork
import app.tether.phone.link.Link
import app.tether.phone.link.Network
import app.tether.phone.ui.StopWords
import app.tether.phone.ui.hasLocalNetwork
import app.tether.phone.ui.sayStopped
import app.tether.phone.sound.AndroidSoundDevice
import app.tether.phone.sound.AndroidSongDevice
import app.tether.phone.sound.LinkSoundPort
import app.tether.phone.sound.SoundDevice
import app.tether.phone.sound.SoundLoop
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import java.io.File
import java.util.concurrent.ConcurrentHashMap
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
 * The clipboard history, what gets into it, and its sync with the PC in use.
 * Nothing that was copied is ever logged, nor are names, keys or log lines.
 */
class ClipboardEngine(
    private val app: TetherApp,
    box: SecretBox = KeystoreBox("tether.clipboard"),
    native: ClipNative? = null,
    private val network: Network = AndroidNetwork(app),
    /** Waits for the PC's calls: "Find my phone", and more. */
    private val rings: PcWait = app.pcWait,
    private val sound: SoundDevice = AndroidSoundDevice(app),
) : Clipboard, NoticedCopies {
    private val folder = File(app.noBackupFilesDir, "clip")
    private val store = ClipStore(
        folder, box, native ?: RealClipNative,
        tablet = app.resources.configuration.smallestScreenWidthDp >= 600,
    ) { app.settings.prefs.value.sync }
    private val files = CopiedFiles(File(folder, "files"))
    /** Where transfers arrive before they move to the chosen folder. */
    private val incoming = File(folder, "incoming")
    private val folders = SaveFolders(app)
    private val public = PublicFiles(app, File(folder, "moved.json"), folders)
    private val pairedFile = File(folder, "pairing")
    private val intake = Intake(app, store, files)
    private val writer = ClipWriter(app)
    private val notices = Notices(app)
    private val notice = SyncNotice(notices)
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
    /** From taking a folder's permission until the setting names it. */
    private val choosing = Any()
    private val pairingLock = Any()

    private val _revision = MutableStateFlow(0L)
    override val revision: StateFlow<Long> = _revision.asStateFlow()
    private val _status = MutableStateFlow(SyncStatus.NotPaired)
    override val status: StateFlow<SyncStatus> = _status.asStateFlow()
    private val _transfers = MutableStateFlow<Map<String, Transfer>>(emptyMap())
    override val transfers: StateFlow<Map<String, Transfer>> = _transfers.asStateFlow()
    /** Files the PC sent that are on their way, with the percent last shown. */
    private val arriving = ConcurrentHashMap<String, Int>()
    private val _access = MutableStateFlow(ClipAccess(false, false, false, false, false))
    override val access: StateFlow<ClipAccess> = _access.asStateFlow()
    private val _copyCheck = MutableStateFlow(CopyCheck())
    override val copyCheck: StateFlow<CopyCheck> = _copyCheck.asStateFlow()

    private val loop = SyncLoop(store, Host(), incoming)
    private val song = AndroidSongDevice(app) { app.settings.prefs.value.pcSong }

    /** The PC in use; `null` while none is paired, and while one takes the place of another. */
    @Volatile private var pc: Pc? = app.pcs.current.value
    /** Lets it control this phone's sound, for as long as the service runs. */
    @Volatile private var sounds: SoundLoop? = pc?.let(::soundsFor)

    private fun soundsFor(pc: Pc): SoundLoop {
        val targets = PcTargets(app, pc.store, network)
        return SoundLoop(
            LinkSoundPort(pc.link),
            sound,
            target = targets::sync,
            stamp = targets::stamp,
            allowed = { app.settings.prefs.value.let { it.sync && it.pcSound } },
            songs = song,
        )
    }

    // The service's life and the log access, all on the main thread.
    private var serving = false
    private var cleanedAt: Long? = null
    private var askPending = false
    private var lastWindow: Long? = null
    private var lastSent: Long? = null
    private var lastWindowSent: Long? = null
    /** A copy taken here that the PC has not had yet. */
    @Volatile private var unsent = false
    /** ...and it was the small window that took it. */
    @Volatile private var unsentFromWindow = false
    /** Fixed for the life of the process: the groups it was started with. */
    private val logGroup: Boolean? by lazy {
        runCatching { hasLogGroup(File("/proc/self/status").readText()) }.getOrNull()
    }
    private val logs by lazy {
        LogAccess(
            scope = app.scope,
            granted = ::readLogsGranted,
            inFront = ::inFront,
            memory = object : LogMemory {
                override var worked: Boolean
                    get() = prefs.getBoolean(LOG_WORKED, false)
                    set(value) = prefs.edit { putBoolean(LOG_WORKED, value) }
                override var command: LogCommand
                    get() = LogCommand.entries.firstOrNull { it.name == prefs.getString(LOG_COMMAND, null) }
                        ?: LogCommand.Probe
                    set(value) = prefs.edit { putString(LOG_COMMAND, value.name) }
            },
            ownUid = Process.myUid(),
            onLine = ::onLogLine,
            changed = ::logChanged,
            clock = SystemClock::elapsedRealtime,
        )
    }
    private val gate = LaunchGate()
    /** Until then, one denial line is the echo of a clip Tether has just set itself. */
    @Volatile private var ownWriteUntil = 0L

    private val listener = ClipboardManager.OnPrimaryClipChangedListener {
        // Android calls this only while the app may read, or not at all.
        readClipboard(explicit = false)
    }

    private val missedCopy = MissedCopy()

    private val screen = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            // Only an unlocked screen can give the small window the focus.
            val locked = app.getSystemService(KeyguardManager::class.java).isKeyguardLocked
            if (intent.action != Intent.ACTION_SCREEN_OFF && !locked && missedCopy.due(SystemClock.elapsedRealtime())) {
                main.post(::openReader)
            }
            loop.poke()
            rings.poke()
            sounds?.poke()
            if (intent.action == Intent.ACTION_USER_PRESENT && _status.value == SyncStatus.Synced) lookAtAudio()
            // What a locked phone offers is not the same.
            showStatus()
            // The service may run for weeks without the app being opened.
            tidy()
        }
    }

    init {
        // Registered for as long as the app runs: in the background Android does not call
        // it, but its refusal is the log line that the watcher looks for.
        main.post { clipboard.addPrimaryClipChangedListener(listener) }
        app.scope.launch {
            app.pcs.current.collectLatest { pc ->
                pc?.repository?.ui?.map { it.phase to it.pcName }?.distinctUntilChanged()?.collect { pairingChanged() }
            }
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
        history(ClipPage(emptyList(), 0)) {
            val page = store.list(tab, query, limit)
            if (page.items.none { it.transferred }) return@history page
            val places = public.places()
            page.copy(items = page.items.map { item ->
                places[item.id]?.takeIf { item.transferred }?.let { item.copy(folder = it.joinToString(" and ")) } ?: item
            })
        }

    override suspend fun meanwhile(tab: ClipTab): ClipPage? = withContext(Dispatchers.IO) {
        runCatching { store.meanwhile(tab) }.getOrNull()
    }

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
        is ClipContent.Files -> content.paths.mapNotNull { located(id, it) }
        is ClipContent.Text -> emptyList()
    }

    private fun typeOf(path: String): String {
        val ending = File(path).extension.lowercase()
        if (ending == "apk") return APK_TYPE
        return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ending) ?: "application/octet-stream"
    }

    /** Where a file of the history is now: in the folder it was saved in, or still with the app. */
    private fun whereabouts(path: String): Whereabouts {
        val moved = public.lookUp(path)?.let(public::whereabouts)
        if (moved == Whereabouts.Here) return moved
        val file = File(path)
        return if ((files.holds(path) || downloaded(file)) && file.isFile) Whereabouts.Here else moved ?: Whereabouts.Gone
    }

    private fun present(path: String) = whereabouts(path) == Whereabouts.Here

    /** An address for one file of an item, and its type; `null` if the file is gone. */
    private fun located(id: String, path: String): Pair<Uri, String>? {
        if (!present(path)) return null
        val moved = public.lookUp(path)?.takeIf { public.readable(it.uri) }
        // Only the app's own copies are ever handed out.
        val uri = moved?.uri?.toUri() ?: runCatching { writer.share(File(path), id) }.getOrNull()
        return uri?.let { it to typeOf(path) }
    }

    override suspend fun open(id: String, folder: Boolean): Opening = history(Opening.Failed) {
        val content = store.content(id) as? ClipContent.Files ?: return@history Opening.Failed
        val places = content.paths.map(::whereabouts)
        if (Whereabouts.Gone in places) return@history Opening.Missing
        if (Whereabouts.Unreachable in places) return@history Opening.Unreachable
        // Several files have no one app: their folder is the way to them.
        val one = content.paths.singleOrNull()?.takeUnless { folder }
        if (one == null) return@history showFolder(content.paths.firstNotNullOfOrNull(public::lookUp))
        val (uri, type) = located(id, one) ?: return@history Opening.Failed
        when {
            type == APK_TYPE -> Opening.Installer
            app.tryStart(viewIntent(uri, type)) -> Opening.Opened
            else -> Opening.NoApp
        }
    }

    private fun showFolder(moved: Moved?) =
        if (folderIntents(moved).any(app::tryStart)) Opening.Folder else Opening.Failed

    // Where files from the PC are saved.

    override suspend fun saveIn(where: SaveIn) = withContext(Dispatchers.IO) {
        synchronized(choosing) { app.settings.setSaveIn(where) }
        releaseFolders()
    }

    override suspend fun saveIn(tree: Uri): Boolean = withContext(Dispatchers.IO) {
        val taken = synchronized(choosing) {
            folders.take(tree, app.settings.prefs.value.saveIn)?.also(app.settings::setSaveIn)
        }
        releaseFolders()
        taken != null
    }

    override suspend fun folderReachable() = withContext(Dispatchers.IO) { folders.reachable(app.settings.prefs.value.saveIn) }

    /** Permissions for folders that are neither chosen nor hold a file of the history. */
    private fun releaseFolders() {
        if (folders.held().all { it.toString() == (app.settings.prefs.value.saveIn as? SaveIn.Folder)?.tree }) return
        // Not while a file is being written into one of them.
        io.launch {
            synchronized(movingFiles) { synchronized(choosing) { public.releaseFolders(app.settings.prefs.value.saveIn) } }
        }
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

    override suspend fun kept() = history(KeptClips()) { store.kept() }

    override suspend fun goBack() = writing.withLock {
        // Files copied since then are not in that history: the next clean-up takes them.
        history(false) { store.goBack().also { changedHere() } }
    }

    override suspend fun deleteKept(after: Boolean) = history(false) { store.deleteKept(after).also { bump() } }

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
            // One that arrived may have been moved or deleted since, and is fetched again.
            val gone = !item.away && !item.fromPhone &&
                (store.content(id) as? ClipContent.Files)?.paths?.all(::present) == false
            if (!item.away && !gone) {
                // It is here already; the move to its folder may have failed.
                finishDownload(id).refused?.let(::sayRefused)
                return@launch
            }
            if (gone) store.fetchAgain(id)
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
        arriving.remove(id)
        notices.cancelIncoming(id)
        loop.cancel(id)
        if (!loop.running()) io.launch { if (store.ensureOpen()) store.cancelDownload(id, File(incoming, id)) }
    }

    /** What became of the files of an item: the folder they are in, `null` if one could not be saved. */
    private class Finished(val folder: String?, val refused: String?)

    private fun finishDownload(id: String): Finished = synchronized(movingFiles) {
        val chosen = app.settings.prefs.value.saveIn
        var refused: String? = null
        // A full phone can throw here as well as answer no.
        val saved = runCatching {
            val content = store.content(id)
            content !is ClipContent.Files ||
                content.paths.filter { downloaded(File(it)) && File(it).isFile }
                    .map { path ->
                        // Fetched again along with others: one still in its folder is not doubled.
                        if (public.lookUp(path)?.let { public.readable(it.uri) } == true) {
                            File(path).delete()
                            true
                        } else {
                            val one = public.save(File(path), chosen)
                            if (one?.instead == true) refused = chosen.name
                            one != null
                        }
                    }
                    .all { it }
        }.getOrDefault(false)
        _transfers.update { if (saved) it - id else it + (id to Transfer(0, 0, failed = true)) }
        bump()
        val folder = if (refused != null) TRANSFER_FOLDER else public.places()[id]?.joinToString(" and ") ?: chosen.name
        Finished(folder.takeIf { saved }, refused)
    }

    /** For a file the person fetched, of which there is no notice. */
    private fun sayRefused(folder: String) =
        say(app.getString(R.string.file_saved, TRANSFER_FOLDER) + ". " + app.getString(R.string.file_refused, folder))

    private var movesResumed = false

    /** Once per run: what arrived but was not moved on, because the app was closed or the phone full. */
    private fun resumeMoves() {
        if (movesResumed) return
        movesResumed = true
        io.launch {
            synchronized(movingFiles) { public.dropUnfinished() }
            if (!store.ensureOpen()) return@launch
            incoming.listFiles().orEmpty()
                .filter { folder -> folder.walk().any { it.isFile } }
                // One still on the PC is half a download, and goes on when asked for.
                .filter { folder -> store.item(folder.name)?.away == false }
                .forEach { finishDownload(it.name) }
        }
    }

    /** Nothing fetches them now; the PC offers them again when it is back. */
    private fun failArriving() = arriving.keys.toList().forEach { arriving.remove(it); notices.cancelIncoming(it) }

    private fun failTransfers() = _transfers.update { all -> all.mapValues { it.value.copy(failed = true) } }

    // Capture.

    /**
     * Read the clipboard now; only works while a window of the app has the focus.
     * [explicit] is the person asking to send it, even if it was taken before.
     * [release] is called once the window is no longer needed, if [Read.Taken].
     * [byWindow]: the small window that the log line opened is the one reading.
     */
    override fun readClipboard(explicit: Boolean, byWindow: Boolean, release: () -> Unit): Read {
        val clip = runCatching { clipboard.primaryClip }.getOrNull() ?: return Read.Unreadable
        val parts = Reading.parts(clip, intake::mayRead) ?: return Read.Nothing.also {
            if (explicit) loop.poke()
        }
        if (!seen.take(clip) && !explicit) return Read.Nothing
        // Someone else's clip has taken the place of anything Tether had put there.
        writer.clear()
        // Sending on purpose makes it the newest copy; found by itself, it keeps its own time.
        val at = if (explicit) 0 else clip.description.timestamp
        keep(parts, announce = explicit, release = release, at = at, byWindow = byWindow)
        return Read.Taken
    }

    /** The guard for whatever another app hands over. */
    fun mayRead(uri: Uri): Boolean = intake.mayRead(uri)

    /** What another app shared to Tether; `false` if there is nothing in it to keep. */
    fun share(intent: Intent, release: () -> Unit): Boolean {
        // Another app's intent may hold anything.
        val parts = runCatching { Reading.parts(intent, intake::mayRead) }.getOrNull() ?: return false
        keep(parts, announce = true, release = release)
        return true
    }

    private fun keep(
        parts: Parts, announce: Boolean, release: () -> Unit, at: Long = 0, byWindow: Boolean = false,
    ): Job = io.launch {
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
                // What is announced was shared or sent by hand.
                when (intake.keep(opened, at, asked = announce)) {
                    Kept.Added -> R.string.clip_added.also {
                        unsent = true
                        unsentFromWindow = byWindow
                        changedHere()
                    }
                    Kept.TooBig -> R.string.clip_too_big
                    Kept.Failed -> R.string.clip_unreadable.also { seen.forget() }
                }
            }
        }
        if (!announce) return@launch
        if (message == R.string.clip_added && stopped()) say(StopWords.KEPT) else say(app.getString(message))
    }

    fun say(message: Int) = say(app.getString(message))

    private fun say(message: String) {
        main.post { Toast.makeText(app, message, Toast.LENGTH_SHORT).show() }
    }

    override val listening: Boolean get() = serving

    // Access, the accessibility service and the log watcher.

    private fun stopped() = app.settings.prefs.value.stopped

    private fun noticing() = CopyNoticer.enabled(app)

    override fun noticerChanged() {
        main.post {
            if (noticing()) {
                // Nothing needs the log now, so Android has no question to ask.
                logs.stop()
                notices.cancelResume()
                ensureService()
            } else if (serving && inFront()) {
                logs.auto()
            }
            refreshAccess()
        }
    }

    private fun readLogsGranted() =
        app.checkSelfPermission(READ_LOGS) == PackageManager.PERMISSION_GRANTED

    override fun refreshAccess() {
        val granted = readLogsGranted()
        val log = logs.state.value
        val overlay = Settings.canDrawOverlays(app)
        val noticing = noticing()
        _access.value = ClipAccess(
            noticing = noticing,
            readLogsGranted = granted,
            logsFlowing = granted && log.flowing,
            overlay = overlay,
            batteryExempt = app.getSystemService(PowerManager::class.java)
                .isIgnoringBatteryOptimizations(app.packageName),
            notifications = app.getSystemService(NotificationManager::class.java).areNotificationsEnabled(),
            logChecking = log.checking,
            logRefused = log.refused,
            logTooSoon = log.tooSoon,
            logBoxSeen = log.windowSeen == true,
            logNoAnswer = log.answer?.kind == LogAnswer.Kind.NONE,
            logQuiet = log.checking && log.quiet,
        )
        _copyCheck.value = CopyCheck(
            noticing = noticing,
            permission = granted,
            logGroup = logGroup,
            overlay = overlay,
            log = log,
            lastWindow = lastWindow,
            lastSent = lastSent,
            lastWindowSent = lastWindowSent,
        )
    }

    private fun inFront(): Boolean {
        val process = RunningAppProcessInfo()
        ActivityManager.getMyMemoryState(process)
        return process.importance == RunningAppProcessInfo.IMPORTANCE_FOREGROUND
    }

    override fun allowLogs() {
        if (stopped()) return sayStopped(app)
        ensureService()
        if (noticing()) return
        logs.ask()
    }

    /** The tap is the person asking, so this asks even if it has never worked yet. */
    override fun resumeTapped() {
        val log = logs.state.value
        if (!app.settings.prefs.value.sync || noticing() || log.checking || log.trial != null || log.flowing) return
        allowLogs()
    }

    override fun tryOtherWays() {
        if (stopped()) return sayStopped(app)
        ensureService()
        logs.tryOthers()
    }

    override fun focusLost() = logs.windowLost()

    /** The log access changed: the screens and the notice that asks to open Tether follow. */
    private fun logChanged() {
        val log = logs.state.value
        if (serving && !log.checking && log.trial == null) {
            if (log.flowing || noticing()) notices.cancelResume() else if (readLogsGranted()) notices.resume()
        }
        // "Log access is on" is said once for each ask.
        if (log.checking) askPending = true
        else if (askPending) {
            askPending = false
            if (log.flowing) say(R.string.clip_log_on)
        }
        refreshAccess()
    }

    private fun onLogLine(line: String) {
        if (isClipboardDenial(line, app.packageName)) denied()
    }

    private fun denied() {
        if (!serving) return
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

    /** The small window has the focus: it can read the clipboard now. */
    override fun windowOpened() {
        missedCopy.seen()
        lastWindow = System.currentTimeMillis()
        refreshAccess()
    }

    /** The small window closed without ever having the focus. */
    fun windowMissed() = missedCopy.missed(SystemClock.elapsedRealtime())

    // The service: sync and background capture live exactly as long as it does.

    fun ensureService() {
        if (!serving && app.settings.prefs.value.sync) ClipService.start(app)
    }

    private fun locked() = app.getSystemService(KeyguardManager::class.java).isDeviceLocked

    fun serviceNotification() = notices.service(_status.value, app.audioOn(), locked())

    private fun showStatus() = notice.show(_status.value, app.audioOn(), locked())

    override fun noticeCleared() = notice.cleared(_status.value, app.audioOn(), locked())

    override fun hideNotice() = notice.hide()

    /** Ask the PC about the phone's sound, so that the notification's button is right. */
    private fun lookAtAudio() {
        val pc = pc?.id ?: return
        app.scope.launch { app.switches.audio(pc = pc) }
    }

    private var audioWatch: Job? = null

    @OptIn(ExperimentalCoroutinesApi::class)
    fun serviceStarted() {
        // The service has just shown its own, also when it was already running.
        notice.started(_status.value, app.audioOn(), locked())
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
        network.watch(::moved)
        loop.start()
        rings.hold(PcWait.User.Sync)
        sounds?.start()
        notices.cancelSyncOff()
        // The button follows what the PC says, from wherever that was learnt.
        audioWatch = app.scope.launch {
            app.pcs.current.flatMapLatest { it?.repository?.ui ?: flowOf(null) }
                .map { app.audioOn() }.distinctUntilChanged().drop(1).collect { showStatus() }
        }
        // In the background Android would say no unasked, and hold to that for a minute.
        when {
            noticing() -> notices.cancelResume()
            inFront() -> logs.auto()
            readLogsGranted() && !logs.state.value.flowing -> notices.resume()
        }
        tidy()
    }

    fun serviceStopped() {
        if (!serving) return
        serving = false
        notice.stopped()
        audioWatch?.cancel()
        app.unregisterReceiver(screen)
        network.stopWatching()
        loop.stop()
        rings.release(PcWait.User.Sync)
        sounds?.stop()
        logs.stop()
        notices.cancelResume()
        failTransfers()
        failArriving()
        refreshAccess()
        refreshStatus()
    }

    override fun appShown() {
        refreshAccess()
        resumeMoves()
        if (app.settings.prefs.value.sync) {
            if (serving) {
                if (!noticing()) logs.auto()
                // Notifications may have been allowed since.
                showStatus()
            } else {
                ensureService()
            }
        }
        readClipboard(explicit = false)
        loop.poke()
        rings.poke()
        sounds?.poke()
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
        if (stopped()) {
            // Both can be there without the service.
            logs.stop()
            notices.cancelSyncOff()
            notices.cancelDownloads()
        }
        refreshStatus()
    }

    override fun networkChanged() {
        rings.restart()
        moved()
    }

    private fun moved() {
        if (!serving) return
        loop.moved()
        sounds?.restart()
    }

    override fun setPcSound(on: Boolean) {
        if (!on) sounds?.stop() else if (serving) sounds?.start()
    }

    override fun songChanged() {
        sounds?.songChanged()
    }

    // A wait that is out already asks for the old thing.
    override fun tellDownloadsChanged() = rings.restart()

    override fun pairingChanged() {
        io.launch {
            paired()
            loop.poke()
            rings.pairingChanged()
            sounds?.pairingChanged()
        }
        refreshStatus()
    }

    override fun leave() {
        pc = null
        loop.leave()
        sounds?.stop()
        sounds = null
        failArriving()
        _transfers.value = emptyMap()
    }

    override fun use() {
        pc = app.pcs.current.value
        sounds?.stop()
        sounds = pc?.let(::soundsFor)
        if (serving) {
            loop.start()
            sounds?.start()
            // Its buttons are for the PC in use.
            showStatus()
        }
        pairingChanged()
    }

    /** What to show while the loop is not running; it says the rest itself. */
    private fun refreshStatus() {
        io.launch {
            val now = when {
                !app.settings.prefs.value.sync -> SyncStatus.Off
                !store.ensureOpen() -> SyncStatus.Locked
                !isPaired() -> SyncStatus.NotPaired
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
    private fun settle(stamp: String) = synchronized(pairingLock) {
        val before = runCatching { pairedFile.readText() }.getOrDefault("")
        if (stamp != before && store.ensureOpen() && store.forget()) {
            _transfers.value = emptyMap()
            runCatching { pairedFile.writeText(stamp) }
        }
    }

    private fun isPaired() = pc?.store?.let { it.record() != null && !it.forgotten } == true

    private fun paired(): Pairing? {
        // Between two PCs there is nothing to settle: the next one says which pairing it is.
        val pc = pc ?: return null.also { if (app.pcs.current.value == null) settle("") }
        val store = pc.store
        val record = store.record()
        val stamp = store.stamp().orEmpty()
        if (pc !== this.pc) return null
        settle(stamp)
        if (record == null || store.forgotten) return null
        val identity = runCatching { store.identity() }.getOrNull() ?: return null
        // Its new address is kept with this PC, whoever is in use by then, and not over a pairing made meanwhile.
        return Pairing(identity, record, stamp, pc.link) { if (store.stamp() == stamp) store.saveRecord(it) }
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
        releaseFolders()
        files.sweep(used)
        // A half-received file waits a day for its transfer to go on.
        CopiedFiles(incoming).sweep(used, settle = 24 * 60 * 60_000L)
    }

    private inner class Host : SyncHost {
        override fun sent() {
            main.post {
                if (!unsent) return@post
                unsent = false
                lastSent = System.currentTimeMillis()
                if (unsentFromWindow) lastWindowSent = lastSent
                refreshAccess()
            }
        }

        override fun conditions() = Conditions(
            sync = app.settings.prefs.value.sync,
            historyOpen = store.ensureOpen(),
            paired = isPaired(),
            localNetwork = hasLocalNetwork(app),
            online = network.online(),
            interactive = app.getSystemService(PowerManager::class.java).isInteractive,
        )

        override fun pairing() = paired()

        override fun metered() = network.metered()

        override fun connected(pairing: Pairing, record: String) = pairing.keep(record)

        override fun status(status: SyncStatus) {
            main.post {
                if (!serving) return@post
                val reached = status == SyncStatus.Synced && _status.value != SyncStatus.Synced
                _status.value = status
                showStatus()
                if (reached) lookAtAudio()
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

        override fun receiving(id: String, transfer: Transfer?) {
            if (transfer == null) {
                arriving.remove(id)
                _transfers.update { it - id }
                notices.cancelIncoming(id)
                return
            }
            var shown: Transfer = transfer
            _transfers.update {
                // A failure keeps the figures it had got to.
                shown = if (transfer.failed) it[id]?.copy(failed = true) ?: transfer else transfer
                it + (id to shown)
            }
            val percent = if (shown.total > 0) (shown.done * 100 / shown.total).toInt() else 0
            val step = if (shown.failed) -1 else percent
            // Only a new percent is worth telling Android.
            if (arriving.put(id, step) != step) notices.incoming(id, percent, shown.failed)
        }

        override fun note(line: String) {
            Log.i(FILES_LOG, line)
        }

        // Off the sync thread: moving a big file takes a while.
        override fun downloaded(id: String) {
            io.launch {
                val done = finishDownload(id)
                if (arriving.remove(id) != null) notices.received(id, done.folder, done.refused)
                else done.refused?.let(::sayRefused)
            }
        }
    }

    private companion object {
        // The name is only a string; the constant is hidden from apps.
        const val FILES_LOG = "TetherFiles"
        const val READ_LOGS = "android.permission.READ_LOGS"
        const val SEEN = "seen"
        const val LOG_WORKED = "log_worked"
        const val LOG_COMMAND = "log_command"
        const val ECHO_MS = 2_000L
        const val TIDY_EVERY_MS = 6 * 60 * 60_000L
    }
}
