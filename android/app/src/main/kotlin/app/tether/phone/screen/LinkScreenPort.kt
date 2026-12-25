package app.tether.phone.screen

import app.tether.phone.data.PcStore
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.Link
import app.tether.phone.link.Network
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

class LinkScreenPort(
    private val link: Link,
    private val store: PcStore,
    private val network: Network,
    private val localNetworkAllowed: () -> Boolean,
) : ScreenPort {
    override fun open(ask: String): ScreenOpened {
        val record = store.record()
        val identity = store.identity()
        if (record == null || identity == null || store.forgotten ||
            !localNetworkAllowed() || !network.online()
        ) {
            return ScreenOpened.No(ScreenPhase.Lost)
        }
        val handle = when (val opened = Answers.open(link.open(identity, record))) {
            is Answer.Ok -> opened.value.handle
            is Answer.Error -> return ScreenOpened.No(screenRefusal(opened))
        }
        val answer = runCatching { Json.parseToJsonElement(link.screenStart(handle, ask)).jsonObject }.getOrNull()
        val info = (answer?.get("ok") as? JsonObject)?.let(ScreenInfo::parse)
        if (info != null) return ScreenOpened.Ok(handle, info)
        link.cut(handle)
        return ScreenOpened.No(
            when (answer?.get("error")?.jsonPrimitive?.content) {
                "screen_off" -> ScreenPhase.SwitchedOff
                "screen_unavailable" -> ScreenPhase.Unavailable
                else -> ScreenPhase.Lost
            },
        )
    }

    override fun next(handle: Long) = link.screenNext(handle)
    override fun wantKey(handle: Long) = link.screenKey(handle)
    override fun cut(handle: Long) = link.cut(handle)
}
