package app.tether.phone

import app.tether.phone.link.After
import app.tether.phone.link.AfterAction
import app.tether.phone.link.AfterPhase
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.Download
import app.tether.phone.link.DownloadAnswer
import app.tether.phone.link.DownloadLook
import app.tether.phone.link.CameraAnswers
import app.tether.phone.link.DownloadAnswers
import app.tether.phone.link.DownloadAsk
import app.tether.phone.link.DownloadState
import app.tether.phone.link.DownloadsAre
import app.tether.phone.link.DownloadsCard
import app.tether.phone.link.DownloadsCardFeed
import app.tether.phone.link.DownloadsFeed
import app.tether.phone.link.DownloadsLine
import app.tether.phone.link.DownloadsList
import app.tether.phone.link.DownloadsMark
import app.tether.phone.link.DownloadsNow
import app.tether.phone.link.DownloadsPort
import app.tether.phone.link.Link
import app.tether.phone.link.LinkCode
import app.tether.phone.link.LinkDownloadsPort
import app.tether.phone.link.LookFile
import app.tether.phone.link.LookFolder
import app.tether.phone.link.WokenAll
import app.tether.phone.link.PcState
import app.tether.phone.link.Unpack
import app.tether.phone.link.UnpackState
import java.lang.reflect.Proxy
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import org.junit.After as Afterwards
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** A pretend PC with downloads. It counts what it is asked. */
internal class FakeDownloads : DownloadsPort {
    val opened = CopyOnWriteArrayList<Long>()
    val cut = CopyOnWriteArrayList<Long>()
    val waits = CopyOnWriteArrayList<Pair<Long, Long>>()
    val cards = CopyOnWriteArrayList<Pair<Long, Long>>()
    val asks = CopyOnWriteArrayList<String>()
    val torrents = CopyOnWriteArrayList<Int>()
    val lists = LinkedBlockingQueue<Answer<DownloadsNow?>>()
    val cardAnswers = LinkedBlockingQueue<Answer<DownloadsCard?>>()
    val answers = LinkedBlockingQueue<Answer<DownloadAnswer>>()

    override fun open(): Answer<DownloadsLine> = Answer.Ok(Line(opened.size + 1L).also { opened += it.number })

    private inner class Line(val number: Long) : DownloadsLine {
        private fun <T> next(from: LinkedBlockingQueue<Answer<T>>): Answer<T> {
            val end = System.nanoTime() + TimeUnit.SECONDS.toNanos(20)
            while (System.nanoTime() < end) {
                // One that is cut takes no answer away from the line after it.
                synchronized(cut) {
                    if (number in cut) return Answer.Error(LinkCode.Unreachable)
                    from.poll()?.let { return it }
                }
                Thread.sleep(2)
            }
            return Answer.Error(LinkCode.Unreachable)
        }
        override fun wait(secs: Int, seen: Long): Answer<DownloadsNow?> {
            assertEquals(30, secs)
            waits += number to seen
            return next(lists)
        }
        override fun card(secs: Int, seen: Long): Answer<DownloadsCard?> {
            assertEquals(30, secs)
            cards += number to seen
            return next(cardAnswers)
        }
        override fun ask(ask: DownloadAsk): Answer<DownloadAnswer> {
            asks += ask.json()
            return next(answers)
        }
        override fun torrent(content: ByteArray): Answer<DownloadAnswer> {
            torrents += content.size
            return next(answers)
        }
        override fun cut() {
            synchronized(cut) { cut += number }
        }
    }
}

class DownloadsLinkTest {
    private val pc = FakeDownloads()
    private val feeds = mutableListOf<() -> Unit>()

    @Afterwards
    fun stop() = feeds.forEach { it() }

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 10_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what" }
            Thread.sleep(5)
        }
    }

    private fun row(id: String, added: Long, state: DownloadState = DownloadState.Downloading) =
        Download(id, "$id.zip", state, added = added)

    // Reading.

    @Test
    fun the_list_of_the_contract_is_read() {
        val text = """{"ok":{"rev":18446744073709551605,"is":"list","full":true,"finished":250,"newer":{"a":[1]},
         "rows":[{"id":"V1StGXR8_Z5jdHi6B-myT","name":"مسلسل","state":"downloading","size":734003200,
                  "done":104857600,"speed":5242880,"files":12,"torrent":true,"added":1798362000000,"newer":1},
                 {"id":"","name":"x"},7,
                 {"id":"b","name":"","state":"finished","done":5,"uploading":true,"up_speed":9,"can_unpack":true,
                  "unpack":{"state":"running","percent":62},"added":2,"finished":3},
                 {"id":"c","name":"c","state":"dreaming","why":"tomorrow","unpack":{"state":"napping"}}],
         "after":{"can":true,"action":"sleep","phase":"counting","seconds":42,"paused":2,"failed":true}}}"""
        assertEquals(
            Answer.Ok(
                DownloadsNow(
                    rev = -11, are = DownloadsAre.Listed, full = true, finished = 250,
                    rows = listOf(
                        Download(
                            "V1StGXR8_Z5jdHi6B-myT", "مسلسل", DownloadState.Downloading, 734003200, 104857600, 5242880,
                            files = 12, torrent = true, added = 1798362000000,
                        ),
                        Download(
                            "b", "", DownloadState.Finished, done = 5, uploading = true, upSpeed = 9, canUnpack = true,
                            unpack = Unpack(UnpackState.Running, 62), added = 2, finished = 3,
                        ),
                        Download("c", "c", DownloadState.Unknown, why = "tomorrow", unpack = Unpack(UnpackState.Unknown)),
                    ),
                    after = After(true, AfterAction.Sleep, AfterPhase.Counting, 42, 2, true),
                ),
            ),
            DownloadAnswers.now(text),
        )
        assertEquals(Answer.Ok(null), DownloadAnswers.now("""{"ok":null}"""))
        assertEquals(
            Answer.Ok(DownloadsNow(5, DownloadsAre.NotRunning, starting = true)),
            DownloadAnswers.now("""{"ok":{"rev":5,"is":"not_running","starting":true}}"""),
        )
        listOf("off", "no_gopeed", "no_answer", "door_closed").forEach {
            assertEquals(it, (DownloadAnswers.now("""{"ok":{"rev":5,"is":"$it"}}""") as Answer.Ok).value!!.are.wire)
        }
        assertEquals(
            Answer.Ok(DownloadsNow(5, DownloadsAre.Unknown)),
            DownloadAnswers.now("""{"ok":{"rev":5,"is":"on_holiday"}}"""),
        )
        assertEquals(Answer.Error(LinkCode.Unavailable), DownloadAnswers.now("""{"error":"unavailable"}"""))
        assertEquals(Answer.Error(LinkCode.Protocol), DownloadAnswers.now("""{"ok":{"is":"list"}}"""))
        assertNull("something newer is not taken for nothing", (DownloadAnswers.now(
            """{"ok":{"rev":5,"is":"list","after":{"can":true,"action":"hibernate"}}}""",
        ) as Answer.Ok).value!!.after!!.action)
    }

    @Test
    fun a_file_can_be_kept_only_while_the_pc_says_so() {
        fun told(more: String) = (DownloadAnswers.now("""{"ok":{"rev":5,"is":"list"$more}}""") as Answer.Ok).value!!
        assertEquals(
            listOf(false, true, false, false, false),
            listOf("", ""","can_keep":true""", ""","can_keep":false""", ""","can_keep":"yes"""", ""","after":{"can_keep":true}""").map { told(it).canKeep },
        )
        val able = DownloadsList.NOTHING.with(told(""","can_keep":true"""))
        assertTrue(able.canKeep)
        assertEquals(false, able.with(told("")).canKeep)
    }

    @Test
    fun the_card_is_read() {
        assertEquals(
            Answer.Ok(DownloadsCard(20, DownloadsAre.Listed, false, 2, 1, 1, 0, 0, 43, 22544384, 3)),
            DownloadAnswers.card(
                """{"ok":{"rev":20,"is":"list","downloading":2,"waiting":1,"paused":1,"failed":0,
                "unpacking":0,"percent":43,"speed":22544384,"finished":3}}""",
            ),
        )
        assertEquals(Answer.Ok(DownloadsCard(2, DownloadsAre.Off)), DownloadAnswers.card("""{"ok":{"rev":2,"is":"off"}}"""))
        assertEquals(Answer.Ok(null), DownloadAnswers.card("""{"ok":null}"""))
    }

    @Test
    fun every_answer_to_an_action_is_read() {
        fun read(ok: String) = (DownloadAnswers.answer("""{"ok":$ok}""") as Answer.Ok).value
        assertEquals(DownloadAnswer.Done, read("""{"is":"ok"}"""))
        assertEquals(DownloadAnswer.Row(row("a", 4)), read("""{"is":"row","row":{"id":"a","name":"a.zip","state":"downloading","added":4}}"""))
        assertEquals(DownloadAnswer.Removed(1, 2, true, "in_use"), read("""{"is":"removed","moved":1,"stayed":2,"folder_stays":true,"why":"in_use"}"""))
        assertEquals(
            DownloadAnswer.FinishedPage(1, 5, 249, listOf(row("a", 4, DownloadState.Finished))),
            read("""{"is":"finished","page":1,"pages":5,"count":249,"rows":[{"id":"a","name":"a.zip","state":"finished","added":4}]}"""),
        )
        assertEquals(DownloadAnswer.Look("a3f5"), read("""{"is":"look","look":"a3f5"}"""))
        assertEquals(DownloadAnswer.Looking, read("""{"is":"looking"}"""))
        assertEquals(DownloadAnswer.LookFailed("not_found"), read("""{"is":"look_failed","why":"not_found"}"""))
        assertEquals(
            DownloadAnswer.Ready(
                "Maps", 66, true, 5, 1, 1, listOf(LookFile(0, "north.zip", "Maps", 13)),
                listOf(LookFolder(0, "Downloads"), LookFolder(1, "Videos")), false,
            ),
            read(
                """{"is":"ready","name":"Maps","size":66,"torrent":true,"count":5,"page":1,"pages":1,
                "files":[{"n":0,"name":"north.zip","folder":"Maps","size":13}],
                "folders":[{"n":0,"name":"Downloads"},{"n":1,"name":"Videos"}]}""",
            ),
        )
        assertEquals(
            DownloadAnswer.Ready("", null, false, 0, 1, 1, emptyList(), emptyList(), true),
            read("""{"is":"ready","web_page":true}"""),
        )
        assertEquals(DownloadAnswer.Added(listOf("a", "b"), 1), read("""{"is":"added","ids":["a","b"],"missing":1}"""))
        assertEquals(DownloadAnswer.AfterIs(After(true)), read("""{"is":"after","after":{"can":true,"action":"nothing"}}"""))
        assertEquals(DownloadAnswer.No("wrong_state"), read("""{"is":"no","why":"wrong_state"}"""))
        assertEquals(DownloadAnswer.No("unknown"), read("""{"is":"no"}"""))
        assertEquals(DownloadAnswer.Unknown, read("""{"is":"poem"}"""))
        assertEquals(
            Answer.Ok(WokenAll(null, true, null, DownloadsMark(7, 1))),
            CameraAnswers.wokenAll("""{"ok":{"ring":null,"paused":true,"downloads":{"mark":7,"count":1}}}"""),
        )
        assertEquals(
            Answer.Ok(WokenAll(3, null, null)),
            CameraAnswers.wokenAll("""{"ok":{"ring":3,"paused":null,"downloads":null}}"""),
        )
    }

    @Test
    fun every_action_is_asked_as_the_contract_has_it() {
        assertEquals(
            listOf(
                """{"do":"start"}""",
                """{"do":"pause","id":"x"}""",
                """{"do":"go_on","id":"x"}""",
                """{"do":"try_again","id":"x"}""",
                """{"do":"remove","id":"x"}""",
                """{"do":"remove_file","id":"x"}""",
                """{"do":"cancel","id":"x"}""",
                """{"do":"cancel","id":"x","keep":true}""",
                """{"do":"finished","page":1}""",
                """{"do":"look","link":"https://example.org/a\"b"}""",
                """{"do":"look_result","look":"a3","page":1,"secs":20}""",
                """{"do":"look_stop","look":"a3"}""",
                """{"do":"download","look":"a3","folder":0,"files":[0,1,3]}""",
                """{"do":"download","look":"a3","folder":2}""",
                """{"do":"unpack","id":"x","delete":false}""",
                """{"do":"unpack","id":"x","delete":true,"password":"tulip"}""",
                """{"do":"after","action":"shut_down"}""",
            ),
            ASKS.map { it.json() },
        )
    }

    @Test
    fun nothing_private_is_said_by_mistake() {
        val name = "secret"
        val row = Download("id-1", name, DownloadState.Paused)
        val said = listOf(
            row, DownloadsNow(1, DownloadsAre.Listed, rows = listOf(row)), DownloadsList.NOTHING.with(row),
            DownloadAnswer.Row(row), DownloadAnswer.FinishedPage(1, 1, 1, listOf(row)),
            DownloadAnswer.Ready(name, 1, true, 1, 1, 1, listOf(LookFile(0, name, name, 1)), listOf(LookFolder(0, name)), false),
            LookFile(0, name, name, 1), LookFolder(0, name),
            DownloadAsk.look("magnet:?$name"), DownloadAsk.unpack("a", false, name),
        )
        said.forEach { assertTrue("${it.javaClass}", name !in "$it") }
    }

    @Test
    fun the_state_says_whether_the_pc_has_downloads() {
        fun of(json: String) = (Answers.state("""{"ok":$json}""") as Answer.Ok).value
        assertNull(of("{}").downloads)
        assertNull(of("""{"downloads":null}""").downloads)
        assertEquals(false, of("""{"downloads":false}""").downloads)
        assertEquals(true, of("""{"downloads":true}""").downloads)
        listOf(null, false, true).forEach {
            assertEquals(it, Answers.storedState(PcState(downloads = it).toJson())!!.downloads)
        }
    }

    // Putting it together.

    @Test
    fun answers_add_up_to_the_list() {
        var list = DownloadsList.NOTHING.with(
            DownloadsNow(1, DownloadsAre.Listed, full = true, more = true, rows = listOf(row("a", 1), row("b", 5)), finished = 9),
        )
        assertTrue(list.more)
        list = list.with(DownloadsNow(2, DownloadsAre.Listed, rows = listOf(row("c", 3)), finished = 9, after = After(true)))
        assertEquals(listOf("b", "c", "a"), list.sorted.map { it.id })
        assertEquals(After(true), list.after)
        // One has finished, one is gone, and one that was never known too.
        list = list.with(
            DownloadsNow(3, DownloadsAre.Listed, rows = listOf(row("a", 1, DownloadState.Finished)), gone = listOf("b", "z"), finished = 10),
        )
        assertEquals(listOf("c"), list.active.map { it.id })
        assertEquals(listOf("a"), list.done.map { it.id })
        assertEquals(10, list.finished)
        assertEquals("not told again", After(true), list.after)
        // While it unpacks, it stands with the others.
        val busy = row("a", 1, DownloadState.Finished).copy(unpack = Unpack(UnpackState.Running, 5))
        assertEquals(listOf("c", "a"), list.with(busy).active.map { it.id })
        list = list.with(DownloadsNow(4, DownloadsAre.NotRunning, starting = true))
        assertEquals(DownloadsAre.NotRunning to true, list.are to list.starting)
        list = list.with(DownloadsNow(5, DownloadsAre.Listed, full = true, finished = 0))
        assertTrue(list.rows.isEmpty() && !list.starting)
    }

    @Test
    fun the_time_left_is_worked_out_here() {
        val row = row("a", 1).copy(size = 1000, done = 400, speed = 100)
        assertEquals(6L, row.secondsLeft)
        assertEquals(7L, row.copy(done = 399).secondsLeft)
        assertEquals(0.4f, row.part!!, 0.001f)
        listOf(row.copy(speed = 0), row.copy(speed = null), row.copy(size = null), row.copy(state = DownloadState.Paused))
            .forEach { assertNull(it.secondsLeft) }
        assertNull(row.copy(size = null).part)
        assertNull(row.copy(size = 0).part)
        assertEquals(1f, row.copy(done = 2000).part!!, 0f)
    }

    // Asking.

    /** Any call but those below is a mistake: an older PC would drop the link. */
    private class OnePc(private val state: String) : Link by none {
        val calls = CopyOnWriteArrayList<String>()
        override fun state(handle: Long) = state.also { calls += "state" }
        override fun cut(handle: Long) { calls += "cut" }
        private fun say(what: String) = """{"error":"unreachable"}""".also { calls += what }
        override fun downloadsWait(handle: Long, secs: Int, seen: Long) = say("wait $handle $secs $seen")
        override fun downloadsCard(handle: Long, secs: Int, seen: Long) = say("card $handle $secs $seen")
        override fun downloads(handle: Long, ask: String) = say("ask $handle")
        override fun downloadsTorrent(handle: Long, torrent: ByteArray) = say("torrent $handle ${torrent.size}")
    }

    /** Everything this app can ask about downloads. */
    private fun everything(link: Link) {
        val port = LinkDownloadsPort(link) { Answer.Ok(5) }
        fun line() = (port.open() as? Answer.Ok)?.value
        line()?.wait(30, 1)
        line()?.card(30, 2)
        line()?.torrent(ByteArray(3))
        ASKS.forEach { line()?.ask(it) }
    }

    @Test
    fun an_older_pc_is_never_asked() {
        listOf("""{"ok":{"volume":4}}""", """{"ok":{"downloads":null}}""", """{"error":"unreachable"}""").forEach { state ->
            val pc = OnePc(state)
            everything(pc)
            assertEquals(3 + ASKS.size, pc.calls.count { it == "cut" })
            assertEquals(setOf("state", "cut"), pc.calls.toSet())
        }
        assertEquals(
            Answer.Error(LinkCode.Unavailable),
            LinkDownloadsPort(OnePc("""{"ok":{}}""")) { Answer.Ok(5) }.open(),
        )
        val unreached = OnePc("")
        assertEquals(
            Answer.Error(LinkCode.NotPaired),
            LinkDownloadsPort(unreached) { Answer.Error(LinkCode.NotPaired) }.open(),
        )
        assertTrue(unreached.calls.isEmpty())
    }

    /** Add download and the share sheet look through this; the way is the same for both. */
    @Test
    fun an_older_pc_is_not_asked_to_look_either() {
        val pc = OnePc("""{"ok":{"volume":4}}""")
        val look = DownloadLook(LinkDownloadsPort(pc) { Answer.Ok(5) })
        fun why(): String? {
            val end = System.currentTimeMillis() + 5_000
            while (look.ui.value.why == null && System.currentTimeMillis() < end) Thread.sleep(3)
            return look.ui.value.why
        }
        look.link("https://example.org/a.zip")
        assertEquals("no_answer", why())
        look.torrent(ByteArray(3))
        assertEquals("no_answer", why())
        look.stop()
        assertEquals(setOf("state", "cut"), pc.calls.toSet())
    }

    @Test
    fun a_field_that_is_left_out_costs_nothing() {
        fun <T> ok(answer: Answer<T>) = (answer as Answer.Ok).value
        val ready = ok(DownloadAnswers.answer("""{"ok":{"is":"ready","files":[{"n":0,"name":"a"},{"n":1}],"folders":[{"n":0}]}}"""))
        assertEquals(listOf(LookFile(0, "a", "", null), LookFile(1, "", "", null)), (ready as DownloadAnswer.Ready).files)
        listOf("ok", "row", "removed", "finished", "look", "looking", "look_failed", "added", "after", "no", "new", "ready").forEach {
            ok(DownloadAnswers.answer("""{"ok":{"is":"$it"}}"""))
        }
        ok(DownloadAnswers.answer("""{"ok":{}}"""))
        ok(CameraAnswers.wokenAll("""{"ok":{}}"""))
        assertNull(ok(CameraAnswers.wokenAll("""{"ok":{"downloads":{}}}""")).downloads)
        val now = ok(DownloadAnswers.now("""{"ok":{"rev":3,"is":"list","after":{}}}"""))!!
        assertTrue(now.gone.isEmpty() && now.rows.isEmpty())
        assertEquals(DownloadsAre.DoorClosed, ok(DownloadAnswers.now("""{"ok":{"rev":3,"is":"door_closed"}}"""))!!.are)
        assertEquals(DownloadsAre.Unknown, ok(DownloadAnswers.now("""{"ok":{"rev":3,"is":"something_new"}}"""))!!.are)
    }

    @Test
    fun a_quiet_state_does_not_forget_how_many_have_finished() {
        val listed = DownloadsList.NOTHING.with(DownloadsNow(1, DownloadsAre.Listed, full = true, finished = 9))
        assertEquals(9, listed.with(DownloadsNow(2, DownloadsAre.NotRunning, finished = 0)).finished)
    }

    @Test
    fun a_finished_row_from_a_later_part_stands_under_finished() {
        val list = DownloadsList.NOTHING
            .with(DownloadsNow(1, DownloadsAre.Listed, full = true, more = true, rows = listOf(row("a", 2)), finished = 1))
            .with(DownloadsNow(2, DownloadsAre.Listed, rows = listOf(row("b", 1, DownloadState.Finished)), finished = 1))
        assertEquals(listOf("a"), list.active.map { it.id })
        assertEquals(listOf("b"), list.done.map { it.id })
    }

    @Test
    fun a_pc_with_downloads_is_asked() {
        listOf("true", "false").forEach { on ->
            val pc = OnePc("""{"ok":{"downloads":$on}}""")
            everything(pc)
            assertEquals(
                listOf("wait 5 30 1", "card 5 30 2", "torrent 5 3") + ASKS.map { "ask 5" },
                pc.calls.filter { it != "state" },
            )
        }
    }

    @Test
    fun the_page_asks_again_with_the_last_rev_until_it_is_left() {
        val feed = DownloadsFeed(pc, longArrayOf(20), gapMs = 1).also { feeds += it::stop }
        Thread.sleep(30)
        assertTrue(pc.opened.isEmpty())
        feed.start()
        pc.lists += Answer.Ok(DownloadsNow(7, DownloadsAre.Listed, full = true, rows = listOf(row("a", 1)), finished = 2))
        until("shown") { feed.ui.value?.rows?.size == 1 }
        pc.lists += Answer.Ok(null)
        until("asked again") { pc.waits.size == 3 }
        assertEquals(listOf(1L to 0L, 1L to 7L, 1L to 7L), pc.waits.toList())
        feed.show(row("a", 1, DownloadState.Paused))
        assertEquals(DownloadState.Paused, feed.ui.value!!.rows["a"]!!.state)
        // One lost connection keeps what is shown, and starts from the beginning.
        pc.lists += Answer.Error(LinkCode.Unreachable)
        until("a new connection") { pc.waits.size == 4 }
        assertEquals(2L to 0L, pc.waits[3])
        assertEquals(1, feed.ui.value!!.rows.size)
        pc.lists += Answer.Error(LinkCode.Unreachable)
        until("not reachable") { feed.ui.value == null }
        until("tried again") { pc.waits.size == 5 }
        feed.stop()
        until("cut") { 3L in pc.cut }
        Thread.sleep(60)
        assertEquals("nothing is asked once the page is left", 5, pc.waits.size)
        assertEquals(3, pc.opened.size)
        assertTrue(pc.cards.isEmpty() && pc.asks.isEmpty())
    }

    /** A PC that answers at once and has nothing new, as one might while its downloads are switched off. */
    @Test
    fun answers_that_bring_nothing_do_not_make_a_wait_spin() {
        val list = DownloadsFeed(pc, longArrayOf(20), gapMs = 1, soonMs = 50).also { feeds += it::stop }
        val card = DownloadsCardFeed(pc, longArrayOf(20), gapMs = 1, soonMs = 50).also { feeds += it::stop }
        repeat(200) {
            pc.lists += Answer.Ok(if (it % 2 == 0) null else DownloadsNow(it.toLong(), DownloadsAre.Off, more = true))
            pc.cardAnswers += Answer.Ok(if (it % 2 == 0) null else DownloadsCard(it.toLong(), DownloadsAre.Off))
        }
        list.start()
        card.start()
        Thread.sleep(500)
        assertTrue("${pc.waits.size} and ${pc.cards.size}", pc.waits.size in 2..11 && pc.cards.size in 2..11)
    }

    @Test
    fun home_asks_only_for_the_card() {
        val feed = DownloadsCardFeed(pc, longArrayOf(20), gapMs = 1).also { feeds += it::stop }
        feed.start()
        val card = DownloadsCard(20, DownloadsAre.Listed, downloading = 2, percent = 43)
        pc.cardAnswers += Answer.Ok(card)
        until("asked again") { pc.cards.size == 2 }
        assertEquals(card, feed.ui.value)
        assertEquals(listOf(1L to 0L, 1L to 20L), pc.cards.toList())
        feed.stop()
        until("cut") { 1L in pc.cut && feed.ui.value == null }
        assertTrue(pc.waits.isEmpty())
    }

    private companion object {
        val none = Proxy.newProxyInstance(Link::class.java.classLoader, arrayOf(Link::class.java)) { _, call, _ ->
            error("${call.name} was called")
        } as Link

        val ASKS = listOf(
            DownloadAsk.Start, DownloadAsk.pause("x"), DownloadAsk.goOn("x"), DownloadAsk.tryAgain("x"),
            DownloadAsk.remove("x"), DownloadAsk.removeFile("x"), DownloadAsk.cancel("x"), DownloadAsk.cancelAndKeep("x"),
            DownloadAsk.finished(1),
            DownloadAsk.look("https://example.org/a\"b"), DownloadAsk.lookResult("a3", 1, 20), DownloadAsk.lookStop("a3"),
            DownloadAsk.download("a3", 0, listOf(0, 1, 3)), DownloadAsk.download("a3", 2),
            DownloadAsk.unpack("x", false), DownloadAsk.unpack("x", true, "tulip"), DownloadAsk.after(AfterAction.ShutDown),
        )
    }
}
