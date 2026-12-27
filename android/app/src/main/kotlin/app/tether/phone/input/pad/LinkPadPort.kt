package app.tether.phone.input.pad

import app.tether.phone.data.PcStore
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.Link
import app.tether.phone.link.LinkCode
import app.tether.phone.link.Network
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

class LinkPadPort(
    private val link: Link,
    private val store: PcStore,
    private val network: Network,
    private val localNetworkAllowed: () -> Boolean,
) : PadPort {
    override fun open(): PadOpened {
        val record = store.record()
        val identity = store.identity()
        if (store.forgotten) return PadOpened.No(PadNo.Forgotten)
        if (record == null || identity == null) return PadOpened.No(PadNo.Failed)
        if (!localNetworkAllowed() || !network.online()) return PadOpened.Lost
        val handle = when (val opened = Answers.open(link.open(identity, record))) {
            is Answer.Ok -> opened.value.handle
            is Answer.Error -> return if (opened.code == LinkCode.NotPaired) PadOpened.No(PadNo.Forgotten) else PadOpened.Lost
        }
        val error = padError(link.padStart(handle, "{}")) ?: return PadOpened.Ok(handle)
        link.cut(handle)
        return error
    }

    override fun send(handle: Long, keys: Int, sticks: Long) = link.padSend(handle, keys, sticks)
    override fun close(handle: Long) = link.close(handle)
    override fun cut(handle: Long) = link.cut(handle)
}

/** What an answer of `padStart` means; `null` when the controller is in. */
internal fun padError(answer: String): PadOpened? {
    val read = runCatching { Json.parseToJsonElement(answer).jsonObject }.getOrNull() ?: return PadOpened.Lost
    val code = read["error"] ?: return if ("ok" in read) null else PadOpened.Lost
    return when (runCatching { code.jsonPrimitive.content }.getOrNull()) {
        "pad_no_driver" -> PadOpened.No(PadNo.NoDriver)
        "pad_driver_off" -> PadOpened.No(PadNo.DriverOff)
        "pad_driver_old" -> PadOpened.No(PadNo.DriverOld)
        "pad_taken" -> PadOpened.No(PadNo.Taken)
        "pad_not_allowed" -> PadOpened.No(PadNo.NotAllowed)
        LinkCode.NotPaired.wire -> PadOpened.No(PadNo.Forgotten)
        // The connection broke, and not the controller.
        LinkCode.Unreachable.wire, LinkCode.Protocol.wire -> PadOpened.Lost
        else -> PadOpened.No(PadNo.Failed)
    }
}
