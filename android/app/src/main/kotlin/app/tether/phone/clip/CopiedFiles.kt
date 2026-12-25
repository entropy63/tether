package app.tether.phone.clip

import java.io.File
import java.io.IOException
import java.io.InputStream
import java.util.UUID

/** A file another app hands over. */
class Source(val name: String?, val release: () -> Unit = {}, val open: () -> InputStream)

class TooBig : IOException("too big")

/**
 * The app's own copies of files that were copied or shared on the phone: the history
 * remembers files by path, and another app's permission to read one does not last.
 * Each copy has its own folder, so that two files of one name never meet.
 */
class CopiedFiles(
    val folder: File,
    private val mostPerCopy: Long = CaptureLimits.COPY_BYTES,
    private val mostKept: Long = CaptureLimits.STORE_BYTES,
) {
    /** The new paths and their size together. Nothing stays behind when it fails. */
    @Synchronized
    fun save(sources: List<Source>): Pair<List<String>, Long> {
        if (sources.isEmpty() || sources.size > CaptureLimits.FILES) throw TooBig()
        val kept = size(folder)
        val into = File(folder, UUID.randomUUID().toString())
        if (!into.mkdirs()) throw IOException("no folder")
        var total = 0L
        try {
            val paths = sources.map { source ->
                val name = freeName(safeName(source.name)) { File(into, it).exists() }
                val file = File(into, name)
                // The name is cleaned; this is the second lock on the same door.
                check(file.canonicalFile.parentFile == into.canonicalFile)
                source.open().use { input ->
                    file.outputStream().use { output ->
                        val buffer = ByteArray(64 * 1024)
                        while (true) {
                            val read = input.read(buffer)
                            if (read < 0) break
                            total += read
                            // Counted as it arrives: a stated size is not to be trusted.
                            if (total > mostPerCopy ||
                                kept + total > mostKept ||
                                into.usableSpace < CaptureLimits.SPARE_BYTES
                            ) {
                                throw TooBig()
                            }
                            output.write(buffer, 0, read)
                        }
                    }
                }
                file.path
            }
            return paths to total
        } catch (e: Throwable) {
            into.deleteRecursively()
            throw e
        }
    }

    fun holds(path: String): Boolean =
        runCatching { File(path).canonicalPath.startsWith(folder.canonicalPath + File.separator) }.getOrDefault(false)

    /**
     * Remove the copies that no item of the history points to any more. One younger
     * than [settle] may still be on its way into the history.
     */
    @Synchronized
    fun sweep(used: Set<String>, settle: Long = SETTLE_MS, now: Long = System.currentTimeMillis()) {
        folder.listFiles().orEmpty().forEach { copy ->
            val wanted = used.any { it == copy.path || it.startsWith(copy.path + File.separator) }
            // A file still growing inside does not change the folder's own time.
            val touched = copy.walk().maxOf { it.lastModified() }
            if (!wanted && now - touched > settle) copy.deleteRecursively()
        }
    }

    private fun size(of: File): Long = of.walkBottomUp().filter { it.isFile }.sumOf { it.length() }

    companion object {
        const val SETTLE_MS = 10 * 60_000L
    }
}
