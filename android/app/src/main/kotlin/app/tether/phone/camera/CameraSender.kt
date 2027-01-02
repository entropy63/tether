package app.tether.phone.camera

import app.tether.phone.link.CameraInfo
import app.tether.phone.link.CameraNo
import app.tether.phone.link.PhotoAsk
import app.tether.phone.link.PhotoNo
import java.nio.ByteBuffer
import kotlin.concurrent.thread

/** How the pictures are from now on. [turn]: quarter turns to the right until they are upright. */
data class Look(val turn: Int, val front: Boolean, val warm: Heat) {
    fun bytes() = byteArrayOf(turn.toByte(), if (front) 1 else 0, minOf(warm.ordinal, 2).toByte())
}

/**
 * One connection to the PC while it lasts, on a thread of its own: a network that takes nothing
 * holds up only this. Everything but [Events] may be called from any thread and never waits.
 */
class CameraSender(
    private val line: CameraLine,
    look: Look,
    fps: Int,
    private val events: Events,
    private val beatMs: Long = 500,
    /** While pictures are left out: the PC's answers are fetched soon. */
    private val eagerMs: Long = 100,
    private val stuckMs: Long = 3_000,
) {
    /** Told on the thread of the connection. */
    interface Events {
        /** There is room again after a picture was left out. */
        fun room()
        fun wantKey()
        /** Another lens, size or part of the picture, or what is sent already. */
        fun use(info: CameraInfo)
        /** The PC wants a photo of what is seen now. */
        fun photo(ask: PhotoAsk)
        /** The PC does not want it any more. */
        fun over()
        /** It broke. Not told after [end] or [cut]. */
        fun lost()
    }

    private class Packet(val kind: Int, val data: ByteArray, val size: Int, val picture: Boolean = false)

    private val lock = Object()
    private val queue = ArrayDeque<Packet>()
    private val spare = ArrayDeque<ByteArray>()
    private val window = SendWindow(fps)
    /** Nothing goes before a picture that stands on its own. */
    private var needKey = true
    private var full = false
    /** The PC wants to know when each picture was taken. */
    @Volatile private var times = line.info.times
    /** And it wants the sound of this phone. */
    @Volatile private var sounds = line.info.sound
    /** Of [queue]. */
    private var sounding = 0
    private var ended = false
    private var why: CameraNo? = null

    init {
        queue.add(Packet(LOOK, look.bytes(), 3))
        thread(name = "tether-camera-line", isDaemon = true) { run() }
    }

    fun look(now: Look) = add(Packet(LOOK, now.bytes(), 3))

    /** In answer to [Events.photo]: there is none. */
    fun noPhoto(photo: Long, why: PhotoNo) = add(Packet(NO_PHOTO, number(photo) + why.byte.code.toByte(), 9))

    private fun number(value: Long) = ByteBuffer.allocate(8).putLong(value).array()

    private fun add(packet: Packet) = synchronized(lock) {
        queue.add(packet)
        lock.notifyAll()
    }

    /** [time]: when it was taken, in microseconds. `false`: the PC has not taken enough of the ones before. It was left out, and [Events.room] follows. */
    fun picture(key: Boolean, data: ByteBuffer, size: Int, time: Long): Boolean = synchronized(lock) {
        if (ended) return true
        if (window.full || size > MOST) {
            needKey = true
            full = window.full
            return !full
        }
        if (needKey && !key) return true
        needKey = false
        val bytes = spare.removeFirstOrNull()?.takeIf { it.size >= size } ?: ByteArray(Integer.highestOneBit(size.coerceAtLeast(SMALL)) * 2)
        data.get(bytes, 0, size)
        window.sent()
        // Just before its picture.
        if (times && time >= 0) queue.add(Packet(TIME, number(time), 8))
        add(Packet(if (key) KEY else PICTURE, bytes, size, picture = true))
        true
    }

    /** One frame of AAC. [time]: when it began, in microseconds of the clock that the pictures have. */
    fun sound(data: ByteBuffer, size: Int, time: Long) = synchronized(lock) {
        // As long as the connection may be stuck, all of it waits; after that it is lost anyway.
        if (ended || !sounds || sounding >= MOST_SOUNDS) return@synchronized
        sounding++
        add(Packet(SOUND, ByteBuffer.allocate(8 + size).putLong(time).put(data).array(), 8 + size))
    }

    /** There is no sound from now on, until the next [sound]. */
    fun noSound(time: Long) = synchronized(lock) {
        if (ended || !sounds) return@synchronized
        sounding++
        add(Packet(SOUND, number(time), 8))
    }

    /** What comes next is of another camera, size or rate. */
    fun anew(fps: Int) = synchronized(lock) {
        needKey = true
        window.rate(fps)
    }

    /** The PC hears why, and then it is over. */
    fun end(why: CameraNo) = synchronized(lock) {
        if (ended) return@synchronized
        this.why = why
        ended = true
        queue.clear()
        lock.notifyAll()
    }

    fun cut() {
        synchronized(lock) {
            ended = true
            why = null
            lock.notifyAll()
        }
        line.cut()
    }

    private fun run() {
        var lastSent = now()
        // Since when the PC has taken nothing although there are as many as may be.
        var stuck = now()
        while (true) {
            val packet = synchronized(lock) {
                while (queue.isEmpty() && !ended) {
                    val rest = lastSent + (if (full) eagerMs else beatMs) - now()
                    if (rest <= 0) break
                    lock.wait(rest)
                }
                val next = if (ended) null else queue.removeFirstOrNull() ?: BEAT
                if (next?.kind == SOUND) sounding--
                next
            } ?: break
            val said = runCatching { line.swap(packet.kind, packet.data, packet.size) }.getOrNull()
            lastSent = now()
            val taken = said?.count { it == TAKEN } ?: 0
            var room = false
            val over = synchronized(lock) {
                if (packet.picture && spare.size < SPARES) spare.add(packet.data)
                window.shown(taken)
                if (taken > 0 || !window.full) stuck = lastSent
                if (full && window.half) {
                    full = false
                    room = true
                }
                ended
            }
            if (over) break
            if (said == null) return lost()
            if (STOP in said) {
                cut()
                return events.over()
            }
            if (room) events.room()
            if (WANT_KEY in said) events.wantKey()
            if (USE in said || VIEW in said) line.use()?.let {
                times = it.times
                sounds = it.sound
                events.use(it)
            }
            if (PHOTO in said) line.photo()?.let(events::photo)
            if (lastSent - stuck >= stuckMs) return lost()
        }
        val last = synchronized(lock) { why } ?: return
        runCatching { line.swap(END, byteArrayOf(last.byte.code.toByte()), 1) }
        runCatching { line.close() }
    }

    private fun lost() {
        val told = synchronized(lock) { ended.also { ended = true } }
        runCatching { line.cut() }
        if (!told) events.lost()
    }

    private fun now() = System.nanoTime() / 1_000_000

    private companion object {
        const val PICTURE = 1
        const val KEY = 2
        const val LOOK = 3
        const val END = 5
        const val TIME = 6
        const val SOUND = 7
        const val NO_PHOTO = 8
        val BEAT = Packet(4, ByteArray(0), 0)

        const val TAKEN = 'a'.code.toByte()
        const val WANT_KEY = 'k'.code.toByte()
        const val USE = 'u'.code.toByte()
        const val VIEW = 'v'.code.toByte()
        const val PHOTO = 'f'.code.toByte()
        const val STOP = 's'.code.toByte()

        /** The link takes no larger picture. */
        const val MOST = 4 shl 20
        const val SMALL = 16 * 1024
        const val SPARES = 4
        /** Some three seconds. */
        const val MOST_SOUNDS = 150
    }
}
