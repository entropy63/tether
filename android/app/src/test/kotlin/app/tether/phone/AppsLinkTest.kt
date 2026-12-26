package app.tether.phone

import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.Command
import app.tether.phone.link.LinkCode
import app.tether.phone.link.PcApp
import app.tether.phone.link.PcApps
import app.tether.phone.link.PcState
import java.util.Base64
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The head and the end of a PNG of this size, which is all the phone looks at before it stores one. */
fun pngHead(width: Int, height: Int, bytes: Int = 40): ByteArray {
    val head = byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13) + "IHDR".toByteArray()
    fun int(n: Int) = byteArrayOf((n ushr 24).toByte(), (n ushr 16).toByte(), (n ushr 8).toByte(), n.toByte())
    val end = int(0) + "IEND".toByteArray() + byteArrayOf(0xAE.toByte(), 0x42, 0x60, 0x82.toByte())
    return (head + int(width) + int(height)).copyOf(bytes - end.size) + end
}

/** The PC's Start menu apps, as the core hands them over. */
class AppsLinkTest {
    private val a = "9f2c51d07a3be846"
    private val b = "00000000000000b2"

    private fun list(text: String) = (Answers.apps(text) as Answer.Ok).value
    private fun app(id: String, name: String = "Music", stamp: String = "1") = """{"id":"$id","name":"$name","stamp":$stamp}"""
    private fun of(vararg apps: String) = list("""{"ok":{"rev":7,"apps":[${apps.joinToString(",")}]}}""")!!.apps

    @Test
    fun the_list_is_read_with_all_of_its_number() {
        val text = """{"ok":{"rev":18446744073709551605,"apps":[{"id":"$a","name":"Calculator","stamp":4294967295}]}}"""
        // The same 64 bits, as Java's long holds them.
        assertEquals(PcApps(-11, listOf(PcApp(a, "Calculator", 4294967295))), list(text))
        assertEquals(Answer.Ok(null), Answers.apps("""{"ok":null}"""))
        assertEquals(Answer.Error(LinkCode.Unavailable), Answers.apps("""{"error":"unavailable"}"""))
        assertEquals(Answer.Error(LinkCode.Protocol), Answers.apps("""{"ok":{"rev":"x","apps":[]}}"""))
        assertEquals(Answer.Error(LinkCode.Protocol), Answers.apps("""{"ok":{"rev":1}}"""))
        assertEquals(Answer.Error(LinkCode.Protocol), Answers.apps("nonsense"))
    }

    @Test
    fun what_is_not_an_app_is_left_out_and_the_rest_stays() {
        val good = PcApp(a, "Music", 1)
        assertEquals(
            listOf(good),
            of(
                app(""), app("9f2c"), app("../../../etc/pwd"), app("9f2c51d07a3be84g"), app("${a}0"),
                app(b, name = "  "), app(b, stamp = "-1"), app(b, stamp = "4294967296"), app(b, stamp = "null"),
                "7", "null", """{"id":["$b"],"name":"Music","stamp":1}""",
                app(a), app(a, name = "Twice"),
            ),
        )
    }

    @Test
    fun a_name_is_one_line_of_at_most_64_characters() {
        assertEquals("Two lines", of(app(a, name = "Two\\nlines ")).single().name)
        // A character outside the first 65536 is never cut in half.
        assertEquals("😀".repeat(64), of(app(a, name = "😀".repeat(70))).single().name)
    }

    @Test
    fun a_list_of_more_than_400_is_refused() {
        fun many(n: Int) = """{"ok":{"rev":1,"apps":[${(1..n).joinToString(",") { app("%016x".format(it)) }}]}}"""
        assertEquals(400, list(many(400))!!.apps.size)
        assertEquals(Answer.Error(LinkCode.Protocol), Answers.apps(many(401)))
    }

    @Test
    fun the_list_is_kept_in_words_it_can_be_read_from() {
        val apps = PcApps(-11, listOf(PcApp(a, "Say \"hi\"\\", 4294967295), PcApp(b, "موسيقى", 0)))
        assertEquals(apps, Answers.storedApps(apps.toJson()))
        assertNull(Answers.storedApps("half a li"))
    }

    private fun icon(id: String, png: ByteArray?) =
        """{"id":"$id","png":${png?.let { "\"${Base64.getEncoder().encodeToString(it)}\"" }}}"""
    private fun icons(vararg icons: String, asked: List<String> = listOf(a, b)) =
        Answers.appIcons("""{"ok":[${icons.joinToString(",")}]}""", asked)

    @Test
    fun icons_are_read_and_an_app_without_one_is_told_apart_from_no_answer() {
        val png = pngHead(96, 96)
        val got = (icons(icon(a, png), icon(b, null)) as Answer.Ok).value
        assertArrayEquals(png, got[a])
        assertTrue(b in got)
        assertNull(got[b])
        // As many as fit: the phone asks again for the rest.
        assertEquals(setOf(a), (icons(icon(a, png)) as Answer.Ok).value.keys)
        assertEquals(Answer.Error(LinkCode.Failed), Answers.appIcons("""{"error":"failed"}""", listOf(a)))
    }

    @Test
    fun a_picture_that_is_not_a_small_png_counts_as_none() {
        val bad = listOf(
            pngHead(97, 96), pngHead(96, 97), pngHead(0, 96), pngHead(-1, 96), pngHead(96, 96, bytes = 20),
            pngHead(96, 96, bytes = 40 * 1024 + 1), pngHead(96, 96).copyOf(39), pngHead(96, 96) + 0, "GIF89a and something more to be long enough".toByteArray(), ByteArray(0),
        )
        bad.forEach { png ->
            val got = (icons(icon(a, png)) as Answer.Ok).value
            assertTrue(a in got && got[a] == null)
        }
        for (text in listOf("\"%%%\"", "\"iVBORw0KGgo\"", "7", "[]")) {
            val got = (icons("""{"id":"$a","png":$text}""") as Answer.Ok).value
            assertTrue(text, a in got && got[a] == null)
        }
        assertEquals(40 * 1024, (icons(icon(a, pngHead(96, 96, 40 * 1024))) as Answer.Ok).value[a]?.size)
    }

    @Test
    fun an_answer_that_would_bring_nothing_forward_is_refused() {
        val none = Answer.Error(LinkCode.Protocol)
        assertEquals(none, icons())
        // Not asked for.
        assertEquals(none, icons(icon(b, null), asked = listOf(a)))
        assertEquals(none, icons(*Array(13) { icon(a, null) }))
        assertEquals(none, Answers.appIcons("""{"ok":null}""", listOf(a)))
        assertEquals(none, Answers.appIcons("""{"ok":["x"]}""", listOf(a)))
    }

    @Test
    fun the_state_says_whether_apps_may_be_opened() {
        fun apps(state: String) = (Answers.state("""{"ok":$state}""") as Answer.Ok).value.apps
        assertTrue(apps("""{"apps":true}"""))
        assertFalse(apps("""{"apps":false}"""))
        // An older PC.
        assertFalse(apps("{}"))
        assertTrue(Answers.storedState(PcState(apps = true).toJson())!!.apps)
        assertEquals("""{"do":"open_app","id":"$a"}""", Command.OpenApp(a).json())
    }
}
