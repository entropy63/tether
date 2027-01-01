package app.tether.phone.link

import app.tether.phone.link.Answers.flag
import app.tether.phone.link.Answers.number
import app.tether.phone.link.Answers.primitive
import app.tether.phone.link.Answers.read
import app.tether.phone.link.Answers.text
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull

/** Reads what the core says of the PC's downloads. A newer PC's fields are passed over, its words are "unknown". */
object DownloadAnswers {
    /** `null` when there is nothing new. */
    fun now(text: String): Answer<DownloadsNow?> = read(text) { ok ->
        if (ok is JsonNull) return@read null
        val o = ok as JsonObject
        DownloadsNow(
            rev = o.rev("rev"),
            are = DownloadsAre.of(o.text("is")),
            starting = o.flag("starting") == true,
            full = o.flag("full") == true,
            more = o.flag("more") == true,
            rows = rows(o),
            gone = o.words("gone"),
            finished = o.count("finished"),
            after = (o["after"] as? JsonObject)?.let(::after),
            canKeep = o.flag("can_keep") == true,
        )
    }

    fun card(text: String): Answer<DownloadsCard?> = read(text) { ok ->
        if (ok is JsonNull) return@read null
        val o = ok as JsonObject
        DownloadsCard(
            rev = o.rev("rev"),
            are = DownloadsAre.of(o.text("is")),
            starting = o.flag("starting") == true,
            downloading = o.count("downloading") ?: 0,
            waiting = o.count("waiting") ?: 0,
            paused = o.count("paused") ?: 0,
            failed = o.count("failed") ?: 0,
            unpacking = o.count("unpacking") ?: 0,
            percent = o.percent(),
            speed = o.bytes("speed"),
            finished = o.count("finished"),
        )
    }

    fun answer(text: String): Answer<DownloadAnswer> = read(text) { ok ->
        val o = ok as JsonObject
        when (o.text("is")) {
            "ok" -> DownloadAnswer.Done
            "row" -> row(o["row"])?.let(DownloadAnswer::Row) ?: DownloadAnswer.Unknown
            "removed" -> DownloadAnswer.Removed(
                moved = o.count("moved") ?: 0,
                stayed = o.count("stayed") ?: 0,
                folderStays = o.flag("folder_stays") == true,
                why = o.text("why"),
            )
            "finished" -> DownloadAnswer.FinishedPage(
                page = o.count("page") ?: 1,
                pages = o.count("pages") ?: 0,
                count = o.count("count") ?: 0,
                rows = rows(o),
            )
            "look" -> o.text("look")?.let(DownloadAnswer::Look) ?: DownloadAnswer.Unknown
            "looking" -> DownloadAnswer.Looking
            "look_failed" -> DownloadAnswer.LookFailed(o.text("why") ?: UNKNOWN)
            "ready" -> DownloadAnswer.Ready(
                name = o.text("name").orEmpty(),
                size = o.bytes("size"),
                torrent = o.flag("torrent") == true,
                count = o.count("count") ?: 0,
                page = o.count("page") ?: 1,
                pages = o.count("pages") ?: 1,
                files = o.objects("files").mapNotNull {
                    LookFile(it.count("n") ?: return@mapNotNull null, it.text("name").orEmpty(), it.text("folder").orEmpty(), it.bytes("size"))
                },
                folders = o.objects("folders").mapNotNull {
                    LookFolder(it.count("n") ?: return@mapNotNull null, it.text("name").orEmpty())
                }.take(FOLDERS),
                webPage = o.flag("web_page") == true,
            )
            "added" -> DownloadAnswer.Added(o.words("ids"), o.count("missing") ?: 0)
            "after" -> (o["after"] as? JsonObject)?.let { DownloadAnswer.AfterIs(after(it)) } ?: DownloadAnswer.Unknown
            "no" -> DownloadAnswer.No(o.text("why") ?: UNKNOWN)
            else -> DownloadAnswer.Unknown
        }
    }

    /** What ended [Link.waitNews]. */
    fun news(text: String): Answer<News> = read(text) {
        val o = it as JsonObject
        News(
            Woken(o.number("ring"), o.flag("paused")),
            (o["downloads"] as? JsonObject)?.takeIf { d -> d.primitive("mark") != null }
                ?.let { d -> DownloadsMark(d.rev("mark"), d.count("count") ?: 0) },
        )
    }

    private const val UNKNOWN = "unknown"
    private const val FOLDERS = 6

    private fun rows(o: JsonObject) = (o["rows"] as? JsonArray).orEmpty().mapNotNull(::row)

    /** One without an id cannot be asked about, and does not cost the others. */
    private fun row(from: JsonElement?): Download? {
        val o = from as? JsonObject ?: return null
        return Download(
            id = o.text("id")?.takeIf { it.isNotEmpty() } ?: return null,
            name = o.text("name").orEmpty(),
            state = DownloadState.of(o.text("state")),
            size = o.bytes("size"),
            done = o.bytes("done") ?: 0,
            speed = o.bytes("speed"),
            files = o.count("files"),
            torrent = o.flag("torrent") == true,
            uploading = o.flag("uploading") == true,
            upSpeed = o.bytes("up_speed"),
            canUnpack = o.flag("can_unpack") == true,
            unpack = (o["unpack"] as? JsonObject)?.let {
                Unpack(UnpackState.of(it.text("state")), it.percent(), it.text("why"))
            },
            why = o.text("why"),
            added = o.number("added") ?: 0,
            finished = o.number("finished"),
        )
    }

    private fun after(o: JsonObject): After {
        val action = o.text("action") ?: AfterAction.Nothing.wire
        return After(
            can = o.flag("can") == true,
            action = AfterAction.entries.firstOrNull { it.wire == action },
            phase = AfterPhase.entries.firstOrNull { it.wire == o.text("phase") } ?: AfterPhase.Off,
            seconds = o.count("seconds") ?: 0,
            paused = o.count("paused") ?: 0,
            failed = o.flag("failed") == true,
        )
    }

    /** All 64 bits of it: it is only ever handed back. */
    private fun JsonObject.rev(key: String) = primitive(key)!!.content.toULong().toLong()

    private fun JsonObject.count(key: String) = number(key)?.coerceIn(0, Int.MAX_VALUE.toLong())?.toInt()
    private fun JsonObject.bytes(key: String) = number(key)?.takeIf { it >= 0 }
    private fun JsonObject.percent() = number("percent")?.coerceIn(0, 100)?.toInt()
    private fun JsonObject.objects(key: String) = (this[key] as? JsonArray).orEmpty().mapNotNull { it as? JsonObject }
    private fun JsonObject.words(key: String) =
        (this[key] as? JsonArray).orEmpty().mapNotNull { (it as? JsonPrimitive)?.contentOrNull }
}
