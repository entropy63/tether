package app.tether.phone.camera

import app.tether.phone.data.PcStore
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.CameraAnswers
import app.tether.phone.link.CameraInfo
import app.tether.phone.link.CameraNo
import app.tether.phone.link.Link
import app.tether.phone.link.LinkCode
import app.tether.phone.link.PhotoAsk

/** The PC, for the camera. Every call blocks. */
interface CameraPort {
    /** A connection of its own, at home only, that carries the video for [call]. */
    fun open(call: Long): Answer<CameraLine>

    /** There is no video for [call]: told over a short connection. `false`: it could not be told. */
    fun sayNo(call: Long, why: CameraNo): Boolean

    /** The person chose the front or the back here. `false`: it could not be told. */
    fun side(front: Boolean): Boolean

    /** A photo that the PC asked for, over a connection of its own. `false`: it does not know what became of it. */
    fun photo(ask: PhotoAsk, jpeg: ByteArray): Boolean
}

/** While no PC is paired. */
object NoCameraPort : CameraPort {
    override fun open(call: Long) = Answer.Error(LinkCode.NotPaired)
    override fun sayNo(call: Long, why: CameraNo) = false
    override fun side(front: Boolean) = false
    override fun photo(ask: PhotoAsk, jpeg: ByteArray) = false
}

/** One connection that carries the video. */
interface CameraLine {
    val info: CameraInfo

    /** What is wanted now, after the PC's `u` or `v`: on the thread of [swap]. */
    fun use(): CameraInfo?

    /** Which photo is wanted, after the PC's `f`; `null`: none. */
    fun photo(): PhotoAsk?

    /** One packet out, and what the PC has said meanwhile; `null`: it is over. One thread at a time. */
    fun swap(kind: Int, data: ByteArray, size: Int): ByteArray?

    /** From any thread, also while [swap] waits. */
    fun cut()

    /** After the last packet, so that the PC still gets it. */
    fun close()
}

class LinkCameraPort(
    private val link: Link,
    private val store: PcStore,
    private val localNetworkAllowed: () -> Boolean,
) : CameraPort {
    private fun connect(): Answer<Long> {
        val record = store.record()
        val identity = runCatching { store.identity() }.getOrNull()
        if (record == null || identity == null || store.forgotten) return Answer.Error(LinkCode.NotPaired)
        if (!localNetworkAllowed()) return Answer.Error(LinkCode.NotHome)
        return when (val opened = Answers.open(link.openHome(identity, record))) {
            is Answer.Ok -> Answer.Ok(opened.value.handle)
            is Answer.Error -> opened
        }
    }

    override fun open(call: Long): Answer<CameraLine> {
        val handle = when (val connected = connect()) {
            is Answer.Ok -> connected.value
            is Answer.Error -> return connected
        }
        return when (val started = CameraAnswers.info(link.cameraStart(handle, call))) {
            is Answer.Ok -> Answer.Ok(Line(link, handle, started.value))
            is Answer.Error -> started.also { link.cut(handle) }
        }
    }

    override fun sayNo(call: Long, why: CameraNo) = tell { Answers.done(link.cameraNo(it, call, why.wire)) }
    override fun side(front: Boolean) = tell { Answers.state(link.cameraSide(it, front)) }

    override fun photo(ask: PhotoAsk, jpeg: ByteArray): Boolean {
        val handle = (connect() as? Answer.Ok)?.value ?: return false
        // The handle is gone after this. Every other error is the PC's own word.
        val sent = Answers.done(link.cameraSendPhoto(handle, ask.call, ask.photo, jpeg))
        return (sent as? Answer.Error)?.code !in listOf(LinkCode.Unreachable, LinkCode.Invalid, LinkCode.Protocol)
    }

    private fun tell(what: (Long) -> Answer<*>): Boolean {
        val handle = (connect() as? Answer.Ok)?.value ?: return false
        try {
            return what(handle) is Answer.Ok
        } finally {
            link.close(handle)
        }
    }

    private class Line(private val link: Link, private val handle: Long, override val info: CameraInfo) : CameraLine {
        override fun use() = (CameraAnswers.info(link.cameraUse(handle)) as? Answer.Ok)?.value
        override fun photo() = (CameraAnswers.photo(link.cameraPhoto(handle)) as? Answer.Ok)?.value
        override fun swap(kind: Int, data: ByteArray, size: Int) = link.cameraSwap(handle, kind, data, size)
        override fun cut() = link.cut(handle)
        override fun close() = link.close(handle)
    }
}
