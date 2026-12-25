package app.tether.phone

import android.content.ClipData
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.PersistableBundle
import app.tether.phone.clip.Backoff
import app.tether.phone.clip.BootReceiver
import app.tether.phone.clip.CaptureLimits
import app.tether.phone.clip.ClipService
import app.tether.phone.clip.ClipWriter
import app.tether.phone.clip.Conditions
import app.tether.phone.clip.CopiedFiles
import app.tether.phone.clip.Images
import app.tether.phone.clip.LaunchGate
import app.tether.phone.clip.LogWatcher
import app.tether.phone.clip.pcAddresses
import app.tether.phone.link.sameSubnet
import app.tether.phone.clip.OWN_MARKER
import app.tether.phone.clip.Parts
import app.tether.phone.clip.Reading
import app.tether.phone.clip.SENSITIVE_MARKER
import app.tether.phone.clip.Seen
import app.tether.phone.clip.Source
import app.tether.phone.clip.SyncStatus
import app.tether.phone.clip.TooBig
import app.tether.phone.clip.freeName
import app.tether.phone.clip.hasForeignLogLines
import app.tether.phone.clip.idleStatus
import app.tether.phone.clip.isClipboardDenial
import app.tether.phone.clip.safeName
import app.tether.phone.clip.statusFor
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.PipedInputStream
import java.io.PipedOutputStream

private const val PACKAGE = "app.tether.phone"

/** The rules of clipboard capture and sync. */
@RunWith(RobolectricTestRunner::class)
class ClipRulesTest {
    @get:Rule val folder = TemporaryFolder()

    private fun marked(clip: ClipData, vararg keys: String) = clip.also {
        it.description.extras = PersistableBundle().apply { keys.forEach { key -> putBoolean(key, true) } }
    }

    private val others = { uri: Uri -> Reading.mayRead(uri, PACKAGE) { null } }

    @Test
    fun only_our_own_denial_line_counts() {
        val line = "E/ClipboardService( 1234): Denying clipboard access to app.tether.phone, " +
            "application is not in focus nor is it a system service for user 0"
        assertTrue(isClipboardDenial(line, PACKAGE))
        assertTrue(isClipboardDenial("Denying clipboard access to app.tether.phone.", PACKAGE))
        assertFalse(isClipboardDenial(line.replace(PACKAGE, "com.example.other"), PACKAGE))
        assertFalse(isClipboardDenial(line.replace(PACKAGE, "app.tether.phone.beta"), PACKAGE))
        assertFalse(isClipboardDenial(line.replace(PACKAGE, "my.app.tether.phone"), PACKAGE))
        assertFalse(isClipboardDenial("app.tether.phone says Denying clipboard access to x.y", PACKAGE))
        assertFalse(isClipboardDenial("E/ClipboardService( 1): Clipboard of app.tether.phone", PACKAGE))
    }

    @Test
    fun log_access_shows_as_lines_of_other_apps() {
        // The second line is from an earlier process of this app.
        val own = sequenceOf(
            "--------- beginning of main",
            "12-25 10:00:00.000 10321  4242  4242 I Tether  : hello",
            "12-25 10:00:00.001 10321  3111  3120 W x       : more",
            "12-25 10:00:00.002 u0_a321  3111  3120 W x       : more",
        )
        assertFalse(hasForeignLogLines(own, 10321))
        assertTrue(hasForeignLogLines(own + "12-25 10:00:01.000  1000  1201  1290 D WifiService: scan", 10321))
        assertTrue(hasForeignLogLines(sequenceOf("12-25 10:00:01.000  root   600   600 I init    : x"), 10321))
        // Without the id column nothing can be told.
        assertFalse(hasForeignLogLines(sequenceOf("12-25 10:00:01.000  1201  1290 D WifiService: scan"), 10321))
        assertFalse(hasForeignLogLines(emptySequence(), 10321))
    }

    @Test
    fun one_watcher_only_and_it_hands_on_every_line() {
        val out = PipedOutputStream()
        val input = PipedInputStream(out)
        var spawned = 0
        val lines = java.util.concurrent.LinkedBlockingQueue<String>()
        val watcher = LogWatcher({ lines.put(it) }) {
            spawned++
            object : Process() {
                override fun getOutputStream() = ByteArrayOutputStream()
                override fun getInputStream() = input
                override fun getErrorStream() = ByteArrayInputStream(ByteArray(0))
                override fun waitFor() = 0
                override fun exitValue() = 0
                override fun destroy() = out.close()
            }
        }
        watcher.start()
        watcher.start()
        assertEquals(1, spawned)
        out.write("one\ntwo\n".toByteArray())
        out.flush()
        assertEquals("one", lines.poll(5, java.util.concurrent.TimeUnit.SECONDS))
        assertEquals("two", lines.poll(5, java.util.concurrent.TimeUnit.SECONDS))
        watcher.stop()
        assertFalse(watcher.running)
    }

    @Test
    fun what_tether_put_there_is_never_taken() {
        val writer = ClipWriter(RuntimeEnvironment.getApplication())
        val own = writer.text("from the PC", private = false)
        assertNull(Reading.parts(own, others))
        assertTrue(own.description.extras!!.getBoolean(OWN_MARKER))
        assertFalse(own.description.extras!!.getBoolean(SENSITIVE_MARKER))
        assertTrue(writer.text("pw", private = true).description.extras!!.getBoolean(SENSITIVE_MARKER))
        assertNull(Reading.parts(marked(ClipData.newPlainText("", "x"), OWN_MARKER), others))
        assertNull(Reading.parts(null as ClipData?, others))
    }

    @Test
    fun a_sensitive_clip_is_private() {
        val plain = Reading.parts(ClipData.newPlainText("", "hello"), others)!!
        assertFalse(plain.private)
        val secret = Reading.parts(marked(ClipData.newPlainText("", "pw"), SENSITIVE_MARKER), others)!!
        assertTrue(secret.private)
    }

    @Test
    fun html_is_taken_as_its_plain_text() {
        val both = ClipData.newHtmlText("", "Hello", "<p>Hello <b>world</b></p>")
        assertEquals("Hello", Reading.plain(Reading.parts(both, others)!!.texts))
        val htmlOnly = listOf(Parts.Text(null, "<p>Hello <b>world</b></p>"))
        assertEquals("Hello world", Reading.plain(htmlOnly))
    }

    @Test
    fun only_content_of_other_apps_is_opened() {
        assertTrue(others(Uri.parse("content://media/external/images/1")))
        assertFalse(others(Uri.parse("file:///data/data/app.tether.phone/files/x")))
        assertFalse(others(Uri.parse("content://app.tether.phone.clipshare/clip/x")))
        assertFalse(others(Uri.parse("content://0@app.tether.phone.clipshare/clip/x")))
        assertFalse(others(Uri.parse("content://app.tether.phone/x")))
        // A provider of this app under any other name.
        assertFalse(Reading.mayRead(Uri.parse("content://elsewhere/x"), PACKAGE) { PACKAGE })

        val file = ClipData("", arrayOf("*/*"), ClipData.Item(Uri.parse("file:///etc/hosts")))
        assertNull(Reading.parts(file, others))
        // A web address that came as a URI is a text.
        val link = ClipData("", arrayOf("text/uri-list"), ClipData.Item(Uri.parse("https://example.com/a")))
        assertEquals("https://example.com/a", Reading.plain(Reading.parts(link, others)!!.texts))
    }

    @Test
    fun a_share_is_read_the_same_way() {
        val text = Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_TEXT, "shared")
        assertEquals("shared", Reading.plain(Reading.parts(text, others)!!.texts))
        val many = Intent(Intent.ACTION_SEND_MULTIPLE).putParcelableArrayListExtra(
            Intent.EXTRA_STREAM,
            arrayListOf(Uri.parse("content://other/1"), Uri.parse("file:///x"), Uri.parse("content://other/2")),
        )
        assertEquals(2, Reading.parts(many, others)!!.uris.size)
        assertNull(Reading.parts(Intent(Intent.ACTION_SEND), others))
        assertNull(Reading.parts(Intent(Intent.ACTION_VIEW).putExtra(Intent.EXTRA_TEXT, "x"), others))
    }

    @Test
    fun the_same_clip_is_taken_once() {
        var saved = 0L
        val seen = Seen({ saved }, { saved = it })
        assertTrue(seen.take(ClipData.newPlainText("", "a")))
        assertFalse(seen.take(ClipData.newPlainText("", "a")))
        assertTrue(seen.take(ClipData.newPlainText("", "b")))
        seen.forget()
        assertTrue(seen.take(ClipData.newPlainText("", "b")))
    }

    @Test
    fun names_from_other_apps_stay_inside_the_folder() {
        mapOf(
            "..\\..\\Windows\\evil.exe" to "evil.exe",
            "/etc/passwd" to "passwd",
            "../../databases/x" to "x",
            ".." to "file",
            "" to "file",
            "a:b*c?.txt" to "a_b_c_.txt",
            "con" to "_con",
            "NUL.txt" to "_NUL.txt",
            "  .hidden" to "hidden",
            "line\nbreak\u0000.txt" to "line_break_.txt",
            "invoice\u202egpj.exe" to "invoice_gpj.exe",
            "Résumé 2026.pdf" to "Résumé 2026.pdf",
        ).forEach { (given, safe) -> assertEquals(given, safe, safeName(given)) }
        assertEquals("file", safeName(null))
        val long = safeName("x".repeat(500) + ".jpeg")
        assertTrue(long.length <= 120 && long.endsWith(".jpeg"))
        assertTrue(safeName("é".repeat(300)).encodeToByteArray().size <= 200)
        assertEquals("a (3).txt", freeName("a.txt") { it == "a.txt" || it == "a (2).txt" })
    }

    private fun source(name: String, text: String) = Source(name) { ByteArrayInputStream(text.toByteArray()) }

    @Test
    fun copied_files_are_bounded_and_swept() {
        val files = CopiedFiles(folder.newFolder("files"), mostPerCopy = 10, mostKept = 25)
        val (paths, bytes) = files.save(listOf(source("../a.txt", "12345"), source("a.txt", "678")))
        assertEquals(listOf("a.txt", "a (2).txt"), paths.map { File(it).name })
        assertEquals(8L, bytes)
        assertTrue(paths.all { files.holds(it) })
        assertFalse(files.holds(files.folder.path + "/../secret"))

        // Too many, too big at once, and too much altogether: nothing is left behind.
        fun copies() = files.folder.listFiles()!!.size
        assertThrows(TooBig::class.java) { files.save(List(CaptureLimits.FILES + 1) { source("$it", "") }) }
        assertThrows(TooBig::class.java) { files.save(listOf(source("big", "12345678901"))) }
        files.save(listOf(source("b", "123456789")))
        files.save(listOf(source("c", "12345678")))
        assertThrows(TooBig::class.java) { files.save(listOf(source("d", "1"))) }
        assertEquals(3, copies())

        val later = System.currentTimeMillis() + CopiedFiles.SETTLE_MS + 1_000
        files.sweep(setOf(paths[0]))
        assertEquals("a young copy stays", 3, copies())
        files.sweep(setOf(paths[0]), now = later)
        assertEquals(1, copies())
    }

    private fun png(width: Int, height: Int) = ByteArrayOutputStream().also {
        Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.PNG, 100, it)
    }.toByteArray()

    private fun size(png: ByteArray) =
        BitmapFactory.decodeByteArray(png, 0, png.size).let { it.width to it.height }

    @Test
    fun pictures_become_bounded_pngs_with_a_small_thumbnail() {
        val picture = Images.prepare(png(400, 200))!!
        assertArrayEquals(byteArrayOf(0x89.toByte(), 'P'.code.toByte()), picture.png.copyOf(2))
        assertEquals(400 to 200, size(picture.png))
        assertEquals(88 to 44, size(picture.thumb))
        val huge = Images.prepare(png(6000, 4000))!!
        val (width, height) = size(huge.png)
        assertTrue(width.toLong() * height <= CaptureLimits.IMAGE_PIXELS)
        assertTrue(width > 4000)
        assertEquals(20 to 10, size(Images.prepare(png(20, 10))!!.thumb))
        assertNull(Images.prepare("not a picture".toByteArray()))
        assertNotNull(Images.prepare(png(1, 1)))
    }

    @Test
    fun errors_become_what_the_screen_shows() {
        assertEquals(SyncStatus.OffOnPc, statusFor("off"))
        assertEquals(SyncStatus.Mismatch, statusFor("protocol"))
        assertEquals(SyncStatus.NotPaired, statusFor("not_paired"))
        assertEquals(SyncStatus.Locked, statusFor("locked"))
        listOf("unreachable", "store", "full", "invalid", "closed", "something new")
            .forEach { assertEquals(SyncStatus.Waiting, statusFor(it)) }
    }

    @Test
    fun connects_only_when_everything_allows_it() {
        val good = Conditions(
            sync = true, historyOpen = true, paired = true, localNetwork = true, wifi = true, interactive = true,
        )
        assertNull(idleStatus(good, transferring = false))
        assertEquals(SyncStatus.Off, idleStatus(good.copy(sync = false), true))
        assertEquals(SyncStatus.Locked, idleStatus(good.copy(historyOpen = false), false))
        assertEquals(SyncStatus.NotPaired, idleStatus(good.copy(paired = false), true))
        assertEquals(SyncStatus.NoLocalNetwork, idleStatus(good.copy(localNetwork = false), true))
        assertEquals(SyncStatus.Waiting, idleStatus(good.copy(wifi = false), true))
        assertEquals(SyncStatus.Waiting, idleStatus(good.copy(interactive = false), false))
        assertNull("a transfer goes on with the screen off", idleStatus(good.copy(interactive = false), true))
    }

    @Test
    fun failures_wait_longer_up_to_a_few_minutes() {
        val backoff = Backoff()
        val waits = List(10) { backoff.next() }
        assertEquals(waits.sorted(), waits)
        assertEquals(180_000L, waits.last())
        backoff.reset()
        assertEquals(waits.first(), backoff.next())
    }

    @Test
    fun a_restart_brings_the_service_back_only_with_the_switch_on() {
        val app = RuntimeEnvironment.getApplication() as TetherApp
        val boot = Intent(Intent.ACTION_BOOT_COMPLETED)
        app.settings.setSync(false)
        BootReceiver().onReceive(app, boot)
        assertNull(shadowOf(app).nextStartedService)
        app.settings.setSync(true)
        BootReceiver().onReceive(app, Intent("something.else"))
        assertNull(shadowOf(app).nextStartedService)
        BootReceiver().onReceive(app, boot)
        assertEquals(ClipService::class.java.name, shadowOf(app).nextStartedService.component!!.className)
    }

    @Test
    fun repeated_log_lines_open_the_reader_sparingly() {
        val gate = LaunchGate(gapMs = 600, most = 3, windowMs = 10_000)
        assertEquals(0L, gate.ask(1_000))
        assertEquals(500L, gate.ask(1_100))
        assertNull("one is already on its way", gate.ask(1_200))
        assertEquals(0L, gate.ask(5_000))
        assertNull("a runaway repeat is cut off", gate.ask(6_000))
        assertEquals(0L, gate.ask(20_000))
    }

    @Test
    fun only_the_pcs_own_subnet_counts_as_home() {
        val own = byteArrayOf(192.toByte(), 168.toByte(), 1, 37)
        assertTrue(sameSubnet(own, 24, "192.168.1.10"))
        assertFalse(sameSubnet(own, 24, "192.168.0.10"))
        assertTrue(sameSubnet(own, 16, "192.168.0.10"))
        assertFalse(sameSubnet(own, 24, "10.0.0.1"))
        assertFalse(sameSubnet(own, 24, "pc.example"))
        assertFalse(sameSubnet(own, 0, "8.8.8.8"))
    }

    @Test
    fun the_pcs_addresses_are_those_paired_and_the_last_that_worked() {
        val record = """{"pc":"ab","addresses":["192.168.1.10"],"last":"192.168.1.20:47900"}"""
        assertEquals(listOf("192.168.1.10", "192.168.1.20"), pcAddresses(record))
        assertEquals(listOf("10.0.0.2"), pcAddresses("""{"addresses":["10.0.0.2"],"last":null}"""))
        assertEquals(emptyList<String>(), pcAddresses("not a record"))
    }
}
