package app.tether.phone.apps

import android.util.AtomicFile
import app.tether.phone.link.Answers
import app.tether.phone.link.PcApp
import app.tether.phone.link.PcApps
import app.tether.phone.link.isIcon
import java.io.File
import java.io.IOException

/**
 * What the phone keeps of the PC's apps, in app-private files: the list and the pins in
 * [kept], the icons in [cache], where Android may clear them. A folder for each PC, named by its
 * `pcId`, and only [paired] ones have any. Every call reads or writes files: never on the main thread.
 * Nothing here is ever logged.
 */
class AppShelf(
    private val kept: File,
    private val cache: File,
    /** In bytes, for each PC. */
    private val mostIcons: Long = 8L * 1024 * 1024,
    private val clock: () -> Long = System::currentTimeMillis,
    private val paired: () -> Collection<String>,
) {
    @Synchronized
    fun list(pc: String): PcApps? = read(listFile(pc))?.let(Answers::storedApps)

    @Synchronized
    fun saveList(pc: String, apps: PcApps) = save(pc) { write(listFile(pc), apps.toJson()) }

    /** The ids in the order they were pinned, also of apps the PC no longer has. */
    @Synchronized
    fun pins(pc: String): List<String> =
        read(pinsFile(pc)).orEmpty().lines().filter(PcApps::isId).distinct().take(PcApps.MOST)

    @Synchronized
    fun savePins(pc: String, ids: List<String>) = save(pc) { write(pinsFile(pc), ids.joinToString("\n")) }

    @Synchronized
    fun icon(pc: String, app: PcApp): ByteArray? {
        val file = File(File(cache, pc), app.file)
        val png = runCatching { file.readBytes() }.getOrNull() ?: return null
        if (!isIcon(png)) {
            file.delete()
            return null
        }
        val now = clock()
        if (now - file.lastModified() > DAY_MS) file.setLastModified(now)
        return png
    }

    @Synchronized
    fun saveIcons(pc: String, icons: Map<PcApp, ByteArray>) = save(pc) {
        val folder = File(cache, pc).apply { mkdirs() }
        for ((app, png) in icons) {
            // Never half a picture if Tether is ended here. After a phone that went off, [isIcon] sees it.
            val part = File(folder, PART)
            part.writeBytes(png)
            part.renameTo(File(folder, app.file))
        }
        trim(folder, icons.keys.associate { it.id to it.file })
    }

    /** Without the older icons of the apps just saved, and then without those used longest ago. */
    private fun trim(folder: File, saved: Map<String, String>) {
        val (old, all) = folder.listFiles().orEmpty().partition {
            val now = saved[it.name.substringBefore('-')]
            it.name == PART || now != null && now != it.name
        }
        old.forEach(File::delete)
        var size = all.sumOf(File::length)
        if (size <= mostIcons) return
        for (file in all.sortedBy(File::lastModified)) {
            size -= file.length()
            file.delete()
            if (size <= mostIcons) return
        }
    }

    /** Only the PCs that are paired now keep anything. */
    @Synchronized
    fun tidy() {
        val pcs = paired()
        for (folder in listOf(kept, cache)) {
            folder.listFiles().orEmpty().filter { it.name !in pcs }.forEach { it.deleteRecursively() }
        }
    }

    private fun listFile(pc: String) = AtomicFile(File(File(kept, pc), "list.json"))
    private fun pinsFile(pc: String) = AtomicFile(File(File(kept, pc), "pins"))

    /** What still comes for a PC that was just removed is not written, and a full phone is no reason to stop. */
    private fun save(pc: String, write: () -> Unit) {
        if (pc !in paired()) return
        try {
            write()
        } catch (e: IOException) {
            // The PC is asked again next time.
        }
    }

    private fun read(file: AtomicFile): String? = try {
        file.readFully().decodeToString()
    } catch (e: IOException) {
        null
    }

    private fun write(file: AtomicFile, text: String) {
        file.baseFile.parentFile?.mkdirs()
        val out = file.startWrite()
        try {
            out.write(text.encodeToByteArray())
            file.finishWrite(out)
        } catch (e: IOException) {
            file.failWrite(out)
            throw e
        }
    }

    private companion object {
        const val PART = "part"
        const val DAY_MS = 24 * 60 * 60_000L

        /** The id is 16 hex digits and the stamp a number: nothing the PC says becomes a path. */
        val PcApp.file get() = "$id-$stamp"
    }
}
