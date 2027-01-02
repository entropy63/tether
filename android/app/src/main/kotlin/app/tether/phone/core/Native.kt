package app.tether.phone.core

/**
 * The shared Rust core (crates/tether-jni). The names must match the `Java_…` functions.
 * Every call blocks on the network: never call one on the main thread.
 * Answers are JSON: `{"ok": …}` or `{"error": "code"}`.
 */
object Native {
    init {
        System.loadLibrary("tether_jni")
    }

    external fun newIdentity(): ByteArray

    external fun pair(identity: ByteArray, qr: String, phoneName: String): String

    /** `home` and `away` say which of the PC's addresses may be tried; `typed` is one entered by hand. */
    external fun open(identity: ByteArray, record: String, home: Boolean, away: Boolean, typed: String): String

    external fun state(handle: Long): String

    external fun run(handle: Long, command: String): String

    /** `events` is a JSON list; empty only says "still here". What is typed is never logged. */
    external fun input(handle: Long, events: String): String

    external fun stats(handle: Long): String

    /** Blocks up to `secs` seconds, until the PC calls this phone with a number other than `seen`. */
    external fun waitRing(handle: Long, secs: Int, seen: Long): String
    external fun waitWatching(handle: Long, secs: Int, seen: Long, paused: Boolean): String

    /**
     * For all that a PC calls a phone for; only for a PC whose state has `downloads` or `camera`. [paused],
     * [downloads] and [camera] are -1 for "not said", and have to be for a PC that does not know of them.
     * [paused] is 1 or 0, [downloads] the last mark of docs/downloads.md, [camera] the phone's switch, and 2 more
     * on a tablet, 4 if it can take photos, 8 if it can say the time of its pictures and 16 if it can send sound,
     * [cameraSeen] the last call it heard of, and [lenses] what it can send.
     */
    external fun waitAll(
        handle: Long, secs: Int, seen: Long, paused: Int, downloads: Long, camera: Int, cameraSeen: Long, lenses: String,
    ): String

    // The phone as the PC's camera: docs/camera.md. Only for a PC whose state has `camera`.

    /** Turns the connection into the video for [call]. After this the handle takes only [cameraSwap], [cameraUse], [close] and [cut]. */
    external fun cameraStart(handle: Long, call: Long): String

    /** Sends the first [size] bytes of [data] as one packet. What the PC has said meanwhile; `null`: it is over. */
    external fun cameraSwap(handle: Long, kind: Int, data: ByteArray, size: Int): ByteArray?

    /** What the PC wants sent now, after its `u` or `v`. Asks nobody and answers at once. */
    external fun cameraUse(handle: Long): String

    /** Which photo the PC wants, after its `f`: once. Asks nobody and answers at once. */
    external fun cameraPhoto(handle: Long): String

    /** Sends the [photo] that the PC asked for in [call]. Not on the video's handle; this one is gone after it. */
    external fun cameraSendPhoto(handle: Long, call: Long, photo: Long, jpeg: ByteArray): String

    /** The front camera or the back one, chosen on the phone. Gives the state after that. */
    external fun cameraSide(handle: Long, front: Boolean): String

    /** Why there is no video for [call]. */
    external fun cameraNo(handle: Long, call: Long, why: String): String

    /** `media` is `{"volume":40,"muted":false,"playing":true}`. See docs/phone-sound.md. */
    external fun mediaReport(handle: Long, media: String): String

    /** Blocks. What the PC asks the phone's media to do. */
    external fun mediaWait(handle: Long, secs: Int): String

    /** Blocks. The PC's volume mixer once it differs from the list `seen`. */
    external fun mixerWait(handle: Long, secs: Int, seen: Long): String

    /** Blocks. What the PC plays once it is not what `seen` stands for. See docs/song.md. */
    external fun songWait(handle: Long, secs: Int, seen: Long): String

    /** Its picture, a small JPEG; empty when the PC plays something else by now. */
    external fun songPicture(handle: Long, id: String): ByteArray?

    /** The picture of what the phone plays, once the PC has asked for it. */
    external fun phonePicture(handle: Long, jpeg: ByteArray): String

    // The PC's downloads: docs/downloads.md. Never for a PC whose state has no `downloads`.

    /** Blocks. The list once it is not what `seen` stands for. */
    external fun downloadsWait(handle: Long, secs: Int, seen: Long): String

    /** Blocks. The same in short, for Home. */
    external fun downloadsCard(handle: Long, secs: Int, seen: Long): String

    /** Can take a minute. Links and passwords in [ask] are never logged. */
    external fun downloads(handle: Long, ask: String): String

    external fun downloadsTorrent(handle: Long, torrent: ByteArray): String

    /** A code for another device: a secret, and over with this connection. */
    external fun invite(handle: Long): String

    /** Blocks up to `secs` seconds, until a device has scanned that code or it is over. */
    external fun inviteWait(handle: Long, secs: Int): String

    external fun inviteAnswer(handle: Long, id: Long, allow: Boolean): String

    /** The apps of the PC's Start menu, or `null` when it is still the list `seen`. */
    external fun apps(handle: Long, seen: Long): String

    /** `ids` is a JSON list of at most 12. The PC answers with as many icons as fit. */
    external fun appIcons(handle: Long, ids: String): String

    /**
     * Turns the connection into the PC's screen. [ask] is `{"screen":null,"height":720,"fps":30}`.
     * After this the handle takes only [screenNext], [screenKey] and [cut].
     */
    external fun screenStart(handle: Long, ask: String): String

    /** The sizes a screen of the PC can be set to; [screen] below 0 is the main one. */
    external fun screenSizes(handle: Long, screen: Int): String

    /** Blocks. One byte of kind and the body; empty once it is over (crates/tether-jni/src/screen.rs). */
    external fun screenNext(handle: Long): ByteArray?

    /** The video decoder needs a picture it can start from. */
    external fun screenKey(handle: Long)

    /**
     * Turns the connection into a controller for the PC's games. [ask] is `{}`, room for later; `ok` is `null`.
     * After this the handle takes only [padSend], [close] and [cut].
     */
    external fun padStart(handle: Long, ask: String): String

    /**
     * The whole controller. Never waits for an answer. [keys] is `buttons shl 16 | lt shl 8 | rt` with XInput's
     * bits, [sticks] is lx, ly, rx and ry of 16 bits each, lx on top. The answer: bits 0-7 the large motor, 8-15
     * the small one, 16-23 unanswered messages, 24-47 the delay in microseconds, 48 not sent, 49 the PC is
     * locked; below 0 it is over.
     */
    external fun padSend(handle: Long, keys: Int, sticks: Long): Long

    external fun close(handle: Long)

    /** [close], even while another thread waits on this connection. */
    external fun cut(handle: Long)

    external fun wake(record: String): String

    // The clipboard history and its sync (crates/tether-jni/src/clip.rs).

    external fun clipOpen(dir: String, key: ByteArray, stateFile: String): String

    external fun clipSetAside(dir: String): String

    external fun clipCall(request: String): String

    external fun clipAddImage(png: ByteArray, thumb: ByteArray, private: Boolean, at: Long): String

    external fun clipImage(id: String): ByteArray

    external fun clipThumb(id: String): ByteArray
}
