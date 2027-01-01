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
    /** `null`: there is no way to the PC now. */
    private fun connect(): Answer<Long>? {
        val record = store.record()
        val identity = store.identity()
        if (record == null || identity == null || store.forgotten ||
            !localNetworkAllowed() || !network.online()
        ) {
            return null
        }
        return when (val opened = Answers.open(link.open(identity, record))) {
            is Answer.Ok -> Answer.Ok(opened.value.handle)
            is Answer.Error -> opened
        }
    }

    /** What [screen] can be set to, `null` for the main one. Blocks, on a connection of its own. */
    fun sizes(screen: Int?): PcSizes {
        val handle = (connect() as? Answer.Ok)?.value ?: return PcSizes(why = ShapeNow.Failed)
        val answer = try {
            Answers.screenSizes(link.screenSizes(handle, screen ?: -1))
        } finally {
            link.close(handle)
        }
        return (answer as? Answer.Ok)?.value ?: PcSizes(why = ShapeNow.Failed)
    }

    override fun open(ask: String): ScreenOpened {
        val handle = when (val connected = connect()) {
            null -> return ScreenOpened.No(ScreenPhase.Lost)
            is Answer.Ok -> connected.value
            is Answer.Error -> return ScreenOpened.No(screenRefusal(connected))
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
