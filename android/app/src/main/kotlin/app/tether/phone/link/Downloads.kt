package app.tether.phone.link

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray

// The PC's downloads, as docs/downloads.md has them. What somebody downloads is private: nothing here
// that holds a name, a link or a password says it in its `toString`.

/** How the downloads stand on the PC. */
enum class DownloadsAre(val wire: String) {
    Listed("list"),
    /** Switched off on the PC. */
    Off("off"),
    NotRunning("not_running"),
    NoGopeed("no_gopeed"),
    NoAnswer("no_answer"),
    DoorClosed("door_closed"),
    Unknown("unknown"),
    ;

    companion object {
        fun of(wire: String?) = entries.firstOrNull { it.wire == wire } ?: Unknown
    }
}

enum class DownloadState(val wire: String) {
    Downloading("downloading"),
    /** For its turn. */
    Waiting("waiting"),
    Paused("paused"),
    Failed("failed"),
    Finished("finished"),
    Unknown("unknown"),
    ;

    companion object {
        fun of(wire: String?) = entries.firstOrNull { it.wire == wire } ?: Unknown
    }
}

enum class UnpackState(val wire: String) {
    Waiting("waiting"),
    Running("running"),
    Done("done"),
    Failed("failed"),
    Unknown("unknown"),
    ;

    companion object {
        fun of(wire: String?) = entries.firstOrNull { it.wire == wire } ?: Unknown
    }
}

data class Unpack(val state: UnpackState, val percent: Int? = null, val why: String? = null) {
    val busy get() = state == UnpackState.Waiting || state == UnpackState.Running
}

/** One download. `null` means the PC does not know. Sizes in bytes, speeds in bytes a second. */
data class Download(
    val id: String,
    val name: String,
    val state: DownloadState,
    val size: Long? = null,
    val done: Long = 0,
    val speed: Long? = null,
    val files: Int? = null,
    val torrent: Boolean = false,
    /** A finished torrent that still gives to others. */
    val uploading: Boolean = false,
    val upSpeed: Long? = null,
    val canUnpack: Boolean = false,
    /** `null`: never unpacked. */
    val unpack: Unpack? = null,
    /** Why it failed: a code. */
    val why: String? = null,
    /** Milliseconds since 1970. */
    val added: Long = 0,
    val finished: Long? = null,
) {
    val unpacking get() = unpack?.busy == true

    /** It stands at the top of the page, not under "Finished". */
    val active get() = state != DownloadState.Finished || unpacking

    /** 0 to 1, or `null` without a size: then there is no bar. */
    val part: Float? get() = size?.takeIf { it > 0 }?.let { (done.toDouble() / it).toFloat().coerceIn(0f, 1f) }

    /** `null` when it cannot be told. */
    val secondsLeft: Long?
        get() {
            val all = size ?: return null
            val each = speed?.takeIf { it > 0 } ?: return null
            if (state != DownloadState.Downloading) return null
            val rest = (all - done).coerceAtLeast(0)
            return rest / each + if (rest % each > 0) 1 else 0
        }

    override fun toString() = "Download"
}

enum class AfterAction(val wire: String) {
    Nothing("nothing"),
    Sleep("sleep"),
    ShutDown("shut_down"),
}

enum class AfterPhase(val wire: String) {
    Off("off"),
    /** For the downloads. */
    Waiting("waiting"),
    Counting("counting"),
}

/** What happens when all downloads finish. */
data class After(
    /** `false`: this PC cannot, nothing is offered. */
    val can: Boolean = false,
    /** `null`: something this app does not know. */
    val action: AfterAction? = AfterAction.Nothing,
    val phase: AfterPhase = AfterPhase.Off,
    /** Left while counting. */
    val seconds: Int = 0,
    /** So many paused downloads hold it up. */
    val paused: Int = 0,
    val failed: Boolean = false,
)

/** What is new since the last question. [rev] only goes back with the next one. */
data class DownloadsNow(
    val rev: Long,
    val are: DownloadsAre,
    val starting: Boolean = false,
    /** Forget all rows known so far. */
    val full: Boolean = false,
    /** Ask again at once. */
    val more: Boolean = false,
    val rows: List<Download> = emptyList(),
    val gone: List<String> = emptyList(),
    /** `null`: not told. */
    val finished: Int? = null,
    val after: After? = null,
    /** An unfinished one can leave the list and what has arrived stays. */
    val canKeep: Boolean = false,
) {
    override fun toString() = "DownloadsNow"
}

/** All that is known of the PC's downloads, put together from one answer after the other. */
data class DownloadsList(
    val are: DownloadsAre,
    val starting: Boolean = false,
    /** Every row the PC has told of, by its id; the other finished ones are on the pages. */
    val rows: Map<String, Download> = emptyMap(),
    /** How many finished ones there are in all. */
    val finished: Int = 0,
    val after: After = After(),
    /** The rest of the same answer is on its way. */
    val more: Boolean = false,
    /** What has left the list since it was last told whole. */
    val gone: Set<String> = emptySet(),
    /** How often it was told whole. */
    val whole: Int = 0,
    /** As the last answer with a list had it: without the word for it, it cannot. */
    val canKeep: Boolean = false,
) {
    /** The newest first. */
    val sorted: List<Download> get() = rows.values.sortedWith(NEWEST)

    /** Downloading, waiting, paused, failed, or being unpacked. */
    val active: List<Download> get() = sorted.filter { it.active }

    /** Finished ones among the rows: they upload, or have only just finished. */
    val done: List<Download> get() = sorted.filterNot { it.active }

    fun with(now: DownloadsNow): DownloadsList {
        // The rows stay known: with the list back, only what has changed is told.
        if (now.are != DownloadsAre.Listed) return copy(are = now.are, starting = now.starting, more = false)
        val kept = if (now.full) emptyMap() else rows
        return DownloadsList(
            are = now.are,
            rows = kept + now.rows.associateBy { it.id } - now.gone.toSet(),
            finished = now.finished ?: finished,
            after = now.after ?: after,
            more = now.more,
            gone = (if (now.full) emptySet() else gone - now.rows.mapTo(mutableSetOf()) { it.id }) + now.gone,
            whole = if (now.full) whole + 1 else whole,
            canKeep = now.canKeep,
        )
    }

    fun without(id: String) = copy(rows = rows - id, gone = gone + id)

    /** One row as an answer to an action has it. */
    fun with(row: Download): DownloadsList = copy(rows = rows + (row.id to row), gone = gone - row.id)

    override fun toString() = "DownloadsList"

    companion object {
        val NOTHING = DownloadsList(DownloadsAre.Unknown)
        val NEWEST = compareByDescending<Download> { it.added }.thenBy { it.id }
    }
}

/** The downloads in short, for Home. */
data class DownloadsCard(
    val rev: Long,
    val are: DownloadsAre,
    val starting: Boolean = false,
    val downloading: Int = 0,
    val waiting: Int = 0,
    val paused: Int = 0,
    val failed: Int = 0,
    val unpacking: Int = 0,
    /** `null`: none of those that download has a known size. */
    val percent: Int? = null,
    val speed: Long? = null,
    /** How many finished ones there are in all; `null`: the PC does not say. */
    val finished: Int? = null,
)

/** One file of what a look has found. [n] is what it is asked for by. */
data class LookFile(val n: Int, val name: String, val folder: String, val size: Long?) {
    override fun toString() = "LookFile"
}

data class LookFolder(val n: Int, val name: String) {
    override fun toString() = "LookFolder"
}

/** What the PC says to a [DownloadAsk]. */
sealed interface DownloadAnswer {
    data object Done : DownloadAnswer
    data class Row(val row: Download) : DownloadAnswer
    data class Removed(val moved: Int, val stayed: Int, val folderStays: Boolean, val why: String?) : DownloadAnswer
    data class FinishedPage(val page: Int, val pages: Int, val count: Int, val rows: List<Download>) : DownloadAnswer {
        override fun toString() = "FinishedPage"
    }
    data class Look(val look: String) : DownloadAnswer
    data object Looking : DownloadAnswer
    data class LookFailed(val why: String) : DownloadAnswer
    data class Ready(
        val name: String,
        val size: Long?,
        val torrent: Boolean,
        /** How many files in all; on [page] are at most 100. */
        val count: Int,
        val page: Int,
        val pages: Int,
        val files: List<LookFile>,
        val folders: List<LookFolder>,
        /** A web page came instead of a file. */
        val webPage: Boolean,
    ) : DownloadAnswer {
        override fun toString() = "Ready"
    }
    data class Added(val ids: List<String>, val missing: Int) : DownloadAnswer
    data class AfterIs(val after: After) : DownloadAnswer

    /** Refused; [why] is a code. */
    data class No(val why: String) : DownloadAnswer

    /** A newer PC says something this app cannot read. */
    data object Unknown : DownloadAnswer
}

/** Something the person wants of the downloads. */
class DownloadAsk private constructor(
    private val what: String,
    private val more: JsonObject,
    /** Only for unpacking: whether the archive goes afterwards. */
    val unpacks: Boolean? = null,
    /** What has arrived is to stay. */
    val keeps: Boolean = false,
) {
    fun json(): String = buildJsonObject {
        put("do", what)
        more.forEach { (key, value) -> put(key, value) }
    }.toString()

    /** Links and passwords are in no log, not even by mistake. */
    override fun toString() = "DownloadAsk($what)"

    companion object {
        private fun of(what: String, id: String) = DownloadAsk(what, buildJsonObject { put("id", id) })
        private fun look(what: String, look: String) = DownloadAsk(what, buildJsonObject { put("look", look) })

        val Start = DownloadAsk("start", JsonObject(emptyMap()))
        fun pause(id: String) = of("pause", id)
        fun goOn(id: String) = of("go_on", id)
        fun tryAgain(id: String) = of("try_again", id)
        fun remove(id: String) = of("remove", id)
        fun removeFile(id: String) = of("remove_file", id)
        /** What has arrived goes to the Recycle Bin. */
        fun cancel(id: String) = of("cancel", id)

        /** What has arrived stays on the disk. Only for a PC that says it can ([DownloadsList.canKeep]). */
        fun cancelAndKeep(id: String) = DownloadAsk(
            "cancel",
            buildJsonObject {
                put("id", id)
                put("keep", true)
            },
            keeps = true,
        )
        fun finished(page: Int) = DownloadAsk("finished", buildJsonObject { put("page", page) })
        fun look(link: String) = DownloadAsk("look", buildJsonObject { put("link", link) })
        fun lookResult(look: String, page: Int, secs: Int) = DownloadAsk(
            "look_result",
            buildJsonObject {
                put("look", look)
                put("page", page)
                put("secs", secs)
            },
        )
        fun lookStop(look: String) = look("look_stop", look)

        /** [files] `null`: all of them. */
        fun download(look: String, folder: Int, files: List<Int>? = null) = DownloadAsk(
            "download",
            buildJsonObject {
                put("look", look)
                put("folder", folder)
                files?.let { putJsonArray("files") { it.forEach { n -> add(n) } } }
            },
        )
        fun unpack(id: String, delete: Boolean, password: String? = null) = DownloadAsk(
            "unpack",
            buildJsonObject {
                put("id", id)
                put("delete", delete)
                password?.let { put("password", it) }
            },
            unpacks = delete,
        )
        fun after(action: AfterAction) = DownloadAsk("after", buildJsonObject { put("action", action.wire) })
    }
}

/** What ended a wait for news: as [Woken], and how many downloads have finished since the last [DownloadsMark]. */
data class News(val woken: Woken, val downloads: DownloadsMark?)

data class DownloadsMark(val mark: Long, val count: Int)
