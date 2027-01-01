package app.tether.phone

import app.tether.phone.link.AfterAction
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.DownloadAnswer
import app.tether.phone.link.CameraAnswers
import app.tether.phone.link.DownloadAnswers
import app.tether.phone.link.DownloadAsk
import app.tether.phone.link.DownloadState
import app.tether.phone.link.DownloadsAre
import app.tether.phone.link.DownloadsCardFeed
import app.tether.phone.link.DownloadsDesk
import app.tether.phone.link.DownloadsFeed
import app.tether.phone.link.DownloadsLine
import app.tether.phone.link.LinkDownloadsPort
import app.tether.phone.link.NativeLink
import app.tether.phone.link.Refused
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeNotNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/**
 * The PC's downloads on the real core, against the pretend PC over loopback.
 * Runs only with `-PhostNativeTest=true`.
 */
@RunWith(RobolectricTestRunner::class)
class DownloadsNativeTest {
    @get:Rule val folder = TemporaryFolder()

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 15_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what" }
            Thread.sleep(20)
        }
    }

    /** Gives the folder of the pretend PC, a way to it, and what to put aside for the end. */
    private fun pretend(test: (File, NativeLink, () -> Answer<Long>, MutableList<() -> Unit>) -> Unit) {
        val program = System.getProperty("tether.fakePc")
        assumeNotNull(program)
        val pcFolder = folder.newFolder("pc")
        val fake = ProcessBuilder(program, "127.0.0.1", pcFolder.path).inheritIO().start()
        val link = NativeLink()
        val open = mutableListOf<() -> Unit>()
        try {
            val qr = File(pcFolder, "qr.txt")
            until("the pretend PC") { qr.exists() && qr.length() > 0 }
            val identity = link.newIdentity()
            val record = (Answers.record(link.pair(identity, qr.readText().trim(), "Test phone")) as Answer.Ok).value
            fun dial(): Answer<Long> = Answer.Ok((Answers.open(link.open(identity, record)) as Answer.Ok).value.handle)
            test(pcFolder, link, ::dial, open)
        } finally {
            open.forEach { runCatching { it() } }
            fake.destroy()
        }
    }

    @Test
    fun the_five_calls_reach_the_pretend_pc() {
        pretend { _, link, dial, open ->
            val port = LinkDownloadsPort(link, dial)
            fun line(): DownloadsLine = (port.open() as Answer.Ok).value.also { open += it::cut }

            val page = DownloadsFeed(port).also { open += it::stop }
            val card = DownloadsCardFeed(port).also { open += it::stop }
            page.start()
            card.start()
            until("the list") { page.ui.value?.let { it.are == DownloadsAre.Listed && it.rows.isNotEmpty() && !it.more } == true }
            until("the card") { card.ui.value?.are == DownloadsAre.Listed }

            val hands = line()
            fun ask(ask: DownloadAsk) = (hands.ask(ask) as Answer.Ok).value
            val moving = page.ui.value!!.active.first { it.state == DownloadState.Downloading }
            assertEquals(DownloadState.Paused, (ask(DownloadAsk.pause(moving.id)) as DownloadAnswer.Row).row.state)
            until("the list tells of it") { page.ui.value!!.rows[moving.id]!!.state == DownloadState.Paused }
            val finished = ask(DownloadAsk.finished(1)) as DownloadAnswer.FinishedPage
            assertEquals(50, finished.rows.size)
            assertEquals(AfterAction.Sleep, (ask(DownloadAsk.after(AfterAction.Sleep)) as DownloadAnswer.AfterIs).after.action)

            // A link, and a torrent file in pieces.
            fun result(first: DownloadAnswer): DownloadAnswer {
                val look = (first as DownloadAnswer.Look).look
                while (true) ask(DownloadAsk.lookResult(look, 1, 20)).let { if (it != DownloadAnswer.Looking) return it }
            }
            val ready = result(ask(DownloadAsk.look("https://example.org/files/many.zip"))) as DownloadAnswer.Ready
            assertTrue(ready.count >= ready.files.size && ready.folders.isNotEmpty())
            assertTrue(result(ask(DownloadAsk.look("https://example.org/missing.zip"))) is DownloadAnswer.LookFailed)
            val torrent = "d8:announce3:url4:infod6:lengthi1e4:name1:aee".encodeToByteArray() + ByteArray(100_000)
            assertTrue(result((hands.torrent(torrent) as Answer.Ok).value) is DownloadAnswer.Ready)

            val waits = (dial() as Answer.Ok).value.also { open += { link.cut(it) } }
            val news = (CameraAnswers.wokenAll(link.waitAll(waits, 5, 0, -1, 0, -1, 0, "[]")) as Answer.Ok).value
            assertNotNull(news.downloads)
            assertEquals(0, news.downloads!!.count)
        }
    }

    @Test
    fun an_unfinished_one_keeps_its_file_only_on_a_pc_that_can() {
        pretend { folder, link, dial, open ->
            val port = LinkDownloadsPort(link, dial)
            val desk = DownloadsDesk(port).also { open += it::stop }
            desk.start()
            until("the list") { desk.list.value?.let { it.are == DownloadsAre.Listed && it.active.size > 1 && !it.more } == true }
            val hands = (port.open() as Answer.Ok).value.also { open += it::cut }
            fun ask(ask: DownloadAsk) = (hands.ask(ask) as Answer.Ok).value
            fun unfinished() = desk.list.value!!.active.filter { it.state != DownloadState.Finished }.map { it.id }

            assertTrue(desk.list.value!!.canKeep)
            val (first, second, third) = unfinished()
            desk.act(first, DownloadAsk.cancelAndKeep(first))
            until("off the list") { first !in desk.list.value!!.rows && first !in desk.ui.value.busy }
            assertEquals(null, desk.ui.value.refused)
            assertEquals(0, (ask(DownloadAsk.cancelAndKeep(second)) as DownloadAnswer.Removed).moved)

            // An older download manager takes its place while the page is open.
            File(folder, "downloads-no-keep").createNewFile()
            until("the list tells of it") { !desk.list.value!!.canKeep }
            desk.act(third, DownloadAsk.cancelAndKeep(third))
            until("refused") { desk.ui.value.refused == Refused(DownloadsDesk.CANNOT_KEEP, third) }
            assertEquals(DownloadAnswer.No("unsupported"), ask(DownloadAsk.cancelAndKeep(third)))
            assertTrue(third in desk.list.value!!.rows)
            assertEquals(1, (ask(DownloadAsk.cancel(third)) as DownloadAnswer.Removed).moved)
        }
    }
}
