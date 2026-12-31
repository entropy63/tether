package app.tether.phone.link

import app.tether.phone.data.PcStore

/**
 * A connection to a PC that has said, over this very connection, that it knows downloads. There is no other
 * way to ask it for any: an older PC drops the link on a request it does not know. Every call but [cut] blocks.
 */
interface DownloadsLine {
    /** `null`: nothing new. */
    fun wait(secs: Int, seen: Long): Answer<DownloadsNow?>
    fun card(secs: Int, seen: Long): Answer<DownloadsCard?>
    fun ask(ask: DownloadAsk): Answer<DownloadAnswer>

    /** The content of a .torrent file, to be looked at. */
    fun torrent(content: ByteArray): Answer<DownloadAnswer>

    /** Shut it, even under one of the others. A look that was begun on it is given up by the PC. */
    fun cut()
}

interface DownloadsPort {
    /** [LinkCode.Unavailable] from a PC without downloads. */
    fun open(): Answer<DownloadsLine>
}

class LinkDownloadsPort(private val link: Link, private val dial: () -> Answer<Long>) : DownloadsPort {
    constructor(link: Link, store: PcStore, network: Network, localNetworkAllowed: () -> Boolean) :
        // The song's way to the PC is the same one.
        this(link, LinkSongPort(link, store, network, localNetworkAllowed)::open)

    override fun open(): Answer<DownloadsLine> {
        val handle = when (val opened = dial()) {
            is Answer.Ok -> opened.value
            is Answer.Error -> return opened
        }
        val state = Answers.state(link.state(handle))
        if (state is Answer.Ok && state.value.downloads != null) return Answer.Ok(LinkDownloadsLine(link, handle))
        link.cut(handle)
        return if (state is Answer.Error) state else Answer.Error(LinkCode.Unavailable)
    }
}

private class LinkDownloadsLine(private val link: Link, private val handle: Long) : DownloadsLine {
    override fun wait(secs: Int, seen: Long) = DownloadAnswers.now(link.downloadsWait(handle, secs, seen))
    override fun card(secs: Int, seen: Long) = DownloadAnswers.card(link.downloadsCard(handle, secs, seen))
    override fun ask(ask: DownloadAsk) = DownloadAnswers.answer(link.downloads(handle, ask.json()))
    override fun torrent(content: ByteArray) = DownloadAnswers.answer(link.downloadsTorrent(handle, content))
    override fun cut() = link.cut(handle)
}
