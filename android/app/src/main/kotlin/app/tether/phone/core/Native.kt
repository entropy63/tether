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

    external fun open(identity: ByteArray, record: String): String

    external fun state(handle: Long): String

    external fun run(handle: Long, command: String): String

    external fun close(handle: Long)

    external fun wake(record: String): String
}
