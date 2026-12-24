package app.tether.phone.link

import app.tether.phone.core.Native

/** The calls of the shared core, so that tests can stand in for it. */
interface Link {
    fun newIdentity(): ByteArray
    fun pair(identity: ByteArray, qr: String, phoneName: String): String
    fun open(identity: ByteArray, record: String): String
    fun state(handle: Long): String
    fun run(handle: Long, command: String): String
    fun close(handle: Long)
    fun wake(record: String): String
}

class NativeLink : Link {
    override fun newIdentity(): ByteArray = Native.newIdentity()
    override fun pair(identity: ByteArray, qr: String, phoneName: String) = Native.pair(identity, qr, phoneName)
    override fun open(identity: ByteArray, record: String) = Native.open(identity, record)
    override fun state(handle: Long) = Native.state(handle)
    override fun run(handle: Long, command: String) = Native.run(handle, command)
    override fun close(handle: Long) = Native.close(handle)
    override fun wake(record: String) = Native.wake(record)
}
