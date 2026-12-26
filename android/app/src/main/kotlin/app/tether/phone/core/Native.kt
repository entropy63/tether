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

    /** `media` is `{"volume":40,"muted":false,"playing":true}`. See docs/phone-sound.md. */
    external fun mediaReport(handle: Long, media: String): String

    /** Blocks. What the PC asks the phone's media to do. */
    external fun mediaWait(handle: Long, secs: Int): String

    /** Blocks. The PC's volume mixer once it differs from the list `seen`. */
    external fun mixerWait(handle: Long, secs: Int, seen: Long): String

    /** The apps of the PC's Start menu, or `null` when it is still the list `seen`. */
    external fun apps(handle: Long, seen: Long): String

    /** `ids` is a JSON list of at most 12. The PC answers with as many icons as fit. */
    external fun appIcons(handle: Long, ids: String): String

    /**
     * Turns the connection into the PC's screen. [ask] is `{"screen":null,"height":720,"fps":30}`.
     * After this the handle takes only [screenNext], [screenKey] and [cut].
     */
    external fun screenStart(handle: Long, ask: String): String

    /** Blocks. One byte of kind and the body; empty once it is over (crates/tether-jni/src/screen.rs). */
    external fun screenNext(handle: Long): ByteArray?

    /** The video decoder needs a picture it can start from. */
    external fun screenKey(handle: Long)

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
