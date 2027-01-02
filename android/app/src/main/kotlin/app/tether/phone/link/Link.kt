package app.tether.phone.link

import app.tether.phone.core.Native

/** The calls of the shared core, so that tests can stand in for it. */
interface Link {
    fun newIdentity(): ByteArray
    fun pair(identity: ByteArray, qr: String, phoneName: String): String
    fun open(identity: ByteArray, record: String): String

    /** As [open], over the ways given. Only [Dialer] calls this. */
    fun dial(identity: ByteArray, record: String, home: Boolean, away: Boolean, typed: String): String =
        open(identity, record)

    fun state(handle: Long): String
    fun run(handle: Long, command: String): String
    fun input(handle: Long, events: String): String
    fun stats(handle: Long): String
    fun waitRing(handle: Long, secs: Int, seen: Long): String

    /** As [waitRing], answered also when the PC's phone-audio pause is no longer [paused]. */
    fun waitWatching(handle: Long, secs: Int, seen: Long, paused: Boolean): String = waitRing(handle, secs, seen)

    /** As [open], over the home network or not at all. */
    fun openHome(identity: ByteArray, record: String): String = open(identity, record)

    // Only for a PC whose state has `downloads` or `camera`, and the rest only for one with `camera`: see [Native].
    fun waitAll(
        handle: Long, secs: Int, seen: Long, paused: Int, downloads: Long, camera: Int, cameraSeen: Long, lenses: String,
    ): String = """{"error":"protocol"}"""
    fun cameraStart(handle: Long, call: Long): String = """{"error":"protocol"}"""
    fun cameraUse(handle: Long): String = """{"error":"protocol"}"""
    fun cameraPhoto(handle: Long): String = """{"error":"protocol"}"""
    fun cameraSendPhoto(handle: Long, call: Long, photo: Long, jpeg: ByteArray): String = """{"error":"protocol"}"""
    fun cameraSide(handle: Long, front: Boolean): String = """{"error":"protocol"}"""
    fun cameraSwap(handle: Long, kind: Int, data: ByteArray, size: Int): ByteArray? = null
    fun cameraNo(handle: Long, call: Long, why: String): String = """{"error":"protocol"}"""
    fun mediaReport(handle: Long, media: String): String
    fun mediaWait(handle: Long, secs: Int): String
    fun mixerWait(handle: Long, secs: Int, seen: Long): String
    fun songWait(handle: Long, secs: Int, seen: Long): String = """{"error":"protocol"}"""
    fun songPicture(handle: Long, id: String): ByteArray = ByteArray(0)
    fun phonePicture(handle: Long, jpeg: ByteArray): String = """{"error":"protocol"}"""
    // Only for a PC whose state has `downloads`; for the first four see [DownloadsPort].
    fun downloadsWait(handle: Long, secs: Int, seen: Long): String = """{"error":"protocol"}"""
    fun downloadsCard(handle: Long, secs: Int, seen: Long): String = """{"error":"protocol"}"""
    fun downloads(handle: Long, ask: String): String = """{"error":"protocol"}"""
    fun downloadsTorrent(handle: Long, torrent: ByteArray): String = """{"error":"protocol"}"""
    fun invite(handle: Long): String = """{"error":"protocol"}"""
    fun inviteWait(handle: Long, secs: Int): String = """{"error":"protocol"}"""
    fun inviteAnswer(handle: Long, id: Long, allow: Boolean): String = """{"error":"protocol"}"""
    fun apps(handle: Long, seen: Long): String
    fun appIcons(handle: Long, ids: String): String
    fun screenStart(handle: Long, ask: String): String = """{"error":"protocol"}"""
    fun screenNext(handle: Long): ByteArray = ByteArray(0)
    /** [screen] below 0 is the PC's main one. */
    fun screenSizes(handle: Long, screen: Int): String = """{"error":"protocol"}"""
    fun screenKey(handle: Long) {}
    fun padStart(handle: Long, ask: String): String = """{"error":"protocol"}"""
    fun padSend(handle: Long, keys: Int, sticks: Long): Long = -1
    fun close(handle: Long)
    /** [close], even while another thread waits on this connection. */
    fun cut(handle: Long)
    fun wake(record: String): String
}

class NativeLink : Link {
    override fun newIdentity(): ByteArray = Native.newIdentity()
    override fun pair(identity: ByteArray, qr: String, phoneName: String) = Native.pair(identity, qr, phoneName)
    override fun open(identity: ByteArray, record: String) = dial(identity, record, true, false, "")
    override fun dial(identity: ByteArray, record: String, home: Boolean, away: Boolean, typed: String) =
        Native.open(identity, record, home, away, typed)
    override fun state(handle: Long) = Native.state(handle)
    override fun run(handle: Long, command: String) = Native.run(handle, command)
    override fun input(handle: Long, events: String) = Native.input(handle, events)
    override fun stats(handle: Long) = Native.stats(handle)
    override fun waitRing(handle: Long, secs: Int, seen: Long) = Native.waitRing(handle, secs, seen)
    override fun waitWatching(handle: Long, secs: Int, seen: Long, paused: Boolean) =
        Native.waitWatching(handle, secs, seen, paused)
    override fun waitAll(
        handle: Long, secs: Int, seen: Long, paused: Int, downloads: Long, camera: Int, cameraSeen: Long, lenses: String,
    ) = Native.waitAll(handle, secs, seen, paused, downloads, camera, cameraSeen, lenses)
    override fun cameraStart(handle: Long, call: Long) = Native.cameraStart(handle, call)
    override fun cameraUse(handle: Long) = Native.cameraUse(handle)
    override fun cameraPhoto(handle: Long) = Native.cameraPhoto(handle)
    override fun cameraSendPhoto(handle: Long, call: Long, photo: Long, jpeg: ByteArray) =
        Native.cameraSendPhoto(handle, call, photo, jpeg)
    override fun cameraSide(handle: Long, front: Boolean) = Native.cameraSide(handle, front)
    override fun cameraSwap(handle: Long, kind: Int, data: ByteArray, size: Int) =
        Native.cameraSwap(handle, kind, data, size)
    override fun cameraNo(handle: Long, call: Long, why: String) = Native.cameraNo(handle, call, why)
    override fun mediaReport(handle: Long, media: String) = Native.mediaReport(handle, media)
    override fun mediaWait(handle: Long, secs: Int) = Native.mediaWait(handle, secs)
    override fun mixerWait(handle: Long, secs: Int, seen: Long) = Native.mixerWait(handle, secs, seen)
    override fun songWait(handle: Long, secs: Int, seen: Long) = Native.songWait(handle, secs, seen)
    override fun songPicture(handle: Long, id: String) = Native.songPicture(handle, id) ?: ByteArray(0)
    override fun phonePicture(handle: Long, jpeg: ByteArray) = Native.phonePicture(handle, jpeg)
    override fun downloadsWait(handle: Long, secs: Int, seen: Long) = Native.downloadsWait(handle, secs, seen)
    override fun downloadsCard(handle: Long, secs: Int, seen: Long) = Native.downloadsCard(handle, secs, seen)
    override fun downloads(handle: Long, ask: String) = Native.downloads(handle, ask)
    override fun downloadsTorrent(handle: Long, torrent: ByteArray) = Native.downloadsTorrent(handle, torrent)
    override fun invite(handle: Long) = Native.invite(handle)
    override fun inviteWait(handle: Long, secs: Int) = Native.inviteWait(handle, secs)
    override fun inviteAnswer(handle: Long, id: Long, allow: Boolean) = Native.inviteAnswer(handle, id, allow)
    override fun apps(handle: Long, seen: Long) = Native.apps(handle, seen)
    override fun appIcons(handle: Long, ids: String) = Native.appIcons(handle, ids)
    override fun screenStart(handle: Long, ask: String) = Native.screenStart(handle, ask)
    override fun screenNext(handle: Long) = Native.screenNext(handle) ?: ByteArray(0)
    override fun screenSizes(handle: Long, screen: Int) = Native.screenSizes(handle, screen)
    override fun screenKey(handle: Long) = Native.screenKey(handle)
    override fun padStart(handle: Long, ask: String) = Native.padStart(handle, ask)
    override fun padSend(handle: Long, keys: Int, sticks: Long) = Native.padSend(handle, keys, sticks)
    override fun close(handle: Long) = Native.close(handle)
    override fun cut(handle: Long) = Native.cut(handle)
    override fun wake(record: String) = Native.wake(record)
}
