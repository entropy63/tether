package app.tether.phone

import android.content.Context
import android.net.ConnectivityManager
import android.net.LinkAddress
import android.net.LinkProperties
import android.net.NetworkCapabilities
import app.tether.phone.link.AndroidTailscale
import app.tether.phone.link.HelperAddress
import app.tether.phone.link.HelperAnswer
import app.tether.phone.link.Tunnel
import app.tether.phone.link.WakeHelper
import app.tether.phone.link.helperAddress
import app.tether.phone.link.helperAnswer
import app.tether.phone.link.helperRequest
import app.tether.phone.link.isTailscale
import java.io.IOException
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowNetworkCapabilities

/**
 * What goes to "Tether Wake" and what is made of its answers. The files in `resources/wake`
 * are the exact requests, which the program's own server took, and what it answered to them.
 */
@RunWith(RobolectricTestRunner::class)
class WakeHelperTest {
    private fun file(name: String) = javaClass.getResourceAsStream("/wake/$name.http")!!.use { it.readBytes() }

    private val laptop = InetAddress.getByAddress(byteArrayOf(100, 101, 102, 103))
    private val server = ServerSocket(0, 50, InetAddress.getLoopbackAddress())
    private val requests = CopyOnWriteArrayList<String>()
    private val finished = CountDownLatch(1)

    private var tailscale = true
    private var entered = "laptop"
    /** What the name leads to. */
    private var found: () -> List<InetAddress> = { listOf(laptop) }
    private val asked = CopyOnWriteArrayList<InetSocketAddress>()

    private val helper = WakeHelper(
        tunnel = {
            if (!tailscale) null else object : Tunnel {
                override fun find(name: String): List<InetAddress> {
                    assertEquals("laptop", name)
                    return found()
                }
                override fun connect(to: InetSocketAddress, millis: Int): Socket {
                    asked += to
                    assertTrue(millis in 1..5_000)
                    return Socket().apply { connect(server.localSocketAddress, millis) }
                }
            }
        },
        entered = { entered },
    )

    /** The pretend laptop: takes each request whole, then does [answer]. */
    private fun laptop(answer: (Socket) -> Unit) {
        thread(isDaemon = true) {
            try {
                while (true) {
                    val socket = server.accept()
                    val text = StringBuilder()
                    while (!text.endsWith("\r\n\r\n")) text.append(socket.getInputStream().read().toChar())
                    requests += text.toString()
                    answer(socket)
                }
            } catch (e: IOException) {
                // The test is over.
            }
        }
    }

    private fun sends(bytes: ByteArray) = laptop { socket -> socket.use { it.getOutputStream().write(bytes) } }

    private fun http(body: String, status: String = "200 OK", more: String = "") = body.toByteArray().let {
        "HTTP/1.1 $status\r\nContent-Type: application/json\r\nContent-Length: ${it.size}\r\n$more\r\n".toByteArray() + it
    }

    private fun json(v: String = "1", name: String = "\"My-PC\"", state: String = "\"waking\"") =
        """{"v":$v,"name":$name,"state":$state,"since":0}"""

    @After
    fun close() {
        finished.countDown()
        server.close()
    }

    @Test
    fun the_address_can_be_pasted_whole_or_in_part() {
        val here = HelperAddress("100.101.102.103", 47830)
        for (text in listOf(
            "http://100.101.102.103:47830", "http://100.101.102.103:47830/", " HTTP://100.101.102.103/\n",
            "100.101.102.103:47830", "100.101.102.103",
        )) assertEquals(text, here, helperAddress(text))
        assertEquals(HelperAddress("laptop", 47830), helperAddress("laptop"))
        assertEquals(HelperAddress("laptop", 80), helperAddress("http://laptop:80/"))
        assertEquals(HelperAddress("Laptop.tail1234.ts.net", 47830), helperAddress("Laptop.tail1234.ts.net"))
        // As it is shown again, and read again.
        assertEquals("100.101.102.103", here.text())
        assertEquals("laptop:80", HelperAddress("laptop", 80).text())
        assertEquals(HelperAddress("laptop", 80), helperAddress("laptop:80"))
    }

    @Test
    fun nothing_else_can_be_entered() {
        for (text in listOf(
            "", " ", "http://", "https://laptop", "https://laptop:47830/", "192.168.1.10", "http://192.168.1.10:47830/",
            "100.63.0.1", "100.128.0.1", "8.8.8.8", "laptop:", "laptop:0", "laptop:65536", "laptop:+80", "laptop:80:80",
            "laptop:٨٠", "laptop:999999", "laptop/wake", "http://laptop/state", "http://me@laptop", "laptop?x", "a b",
            "[fd7a:115c:a1e0::1]:47830", "http://http://laptop", "47830", "lap\r\ntop",
        )) assertNull(text, helperAddress(text))
    }

    @Test
    fun only_tailscales_own_range_counts() {
        fun ip(vararg part: Int) = InetAddress.getByAddress(ByteArray(part.size) { part[it].toByte() })
        assertTrue(isTailscale(ip(100, 64, 0, 0)))
        assertTrue(isTailscale(ip(100, 127, 255, 255)))
        for (no in listOf(ip(100, 63, 0, 1), ip(100, 128, 0, 1), ip(192, 168, 1, 10), ip(127, 0, 0, 1), ip(8, 8, 8, 8))) {
            assertFalse("$no", isTailscale(no))
        }
        assertFalse(isTailscale(ip(0x64, 0x64, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1)))
    }

    @Test
    fun the_requests_are_byte_for_byte_what_the_program_took() {
        assertArrayEquals(file("wake"), helperRequest(true, laptop, 47830))
        assertArrayEquals(file("state"), helperRequest(false, laptop, 47830))
    }

    @Test
    fun the_programs_own_answers_are_understood() {
        assertEquals(HelperAnswer.Wakes("My-PC"), helperAnswer(file("state-answer")))
        val whole = file("wake-answer")
        assertEquals(HelperAnswer.Wakes("My-PC"), helperAnswer(whole))
        // In whatever pieces it comes.
        for (n in 0 until whole.size) assertNull("$n", helperAnswer(whole.copyOf(n)))
        // The names Windows allows, as the program writes them.
        assertEquals(HelperAnswer.Wakes("Büro \"PC\""), helperAnswer(http(json(name = "\"Büro \\\"PC\\\"\""))))
        assertEquals(HelperAnswer.Wakes("x".repeat(63)), helperAnswer(http(json(name = "\"${"x".repeat(63)}\""))))
    }

    @Test
    fun an_answer_that_is_not_the_programs_is_not_believed() {
        val bad = mapOf(
            "version" to http(json(v = "2")),
            "version as text" to http(json(v = "\"1\"")),
            "no version" to http("""{"name":"My-PC","state":"waking"}"""),
            "no name" to http("""{"v":1,"state":"waking"}"""),
            "empty name" to http(json(name = "\" \"")),
            "name is a number" to http(json(name = "5")),
            "long name" to http(json(name = "\"${"x".repeat(64)}\"")),
            "line break in the name" to http(json(name = "\"My\\nPC\"")),
            "turned letters in the name" to http(json(name = "\"My\\u202ePC\"")),
            "half a letter in the name" to http(json(name = "\"My\\ud800PC\"")),
            "state" to http(json(state = "\"gone\"")),
            "a list" to http("[1]"),
            "no json" to http("<html>Welcome</html>"),
            "nothing" to http(""),
            "very deep" to http("[".repeat(3_500)),
            "broken letters" to http("").let { "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n".toByteArray() + byteArrayOf(-1, -2) },
            "redirect" to http(json(), "302 Found", "Location: http://laptop/\r\n"),
            "refused" to http("Not allowed.", "403 Forbidden"),
            "status" to http(json(), "2000 OK"),
            "no http" to "SSH-2.0-OpenSSH_9.9\r\n\r\n".toByteArray(),
            "no length" to "HTTP/1.1 200 OK\r\n\r\n${json()}".toByteArray(),
            "two lengths" to http(json(), more = "Content-Length: 5\r\n"),
            "below nothing" to "HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n".toByteArray(),
            "chunks" to http(json(), more = "Transfer-Encoding: chunked\r\n"),
            "announces too much" to "HTTP/1.1 200 OK\r\nContent-Length: 4096\r\n\r\n".toByteArray(),
        )
        bad.forEach { (what, bytes) -> assertEquals(what, HelperAnswer.Strange, helperAnswer(bytes)) }
    }

    @Test
    fun it_asks_the_address_that_was_entered() {
        sends(file("wake-answer"))
        assertTrue(helper.wake(10_000))
        assertEquals(HelperAnswer.Wakes("My-PC"), helper.look())
        entered = "100.101.102.104:80"
        assertTrue(helper.wake(10_000))
        assertEquals(
            listOf(
                InetSocketAddress(laptop, 47830), InetSocketAddress(laptop, 47830),
                InetSocketAddress(InetAddress.getByAddress(byteArrayOf(100, 101, 102, 104)), 80),
            ),
            asked,
        )
        assertEquals(listOf("POST /wake", "GET /state", "POST /wake"), requests.map { it.substringBefore(" HTTP") })
        assertEquals(String(file("wake")), requests[0])
    }

    @Test
    fun nothing_is_sent_outside_tailscale() {
        sends(file("wake-answer"))
        tailscale = false
        assertEquals(HelperAnswer.NotReached, helper.look())
        tailscale = true
        found = { listOf(InetAddress.getByAddress(byteArrayOf(192.toByte(), 168.toByte(), 1, 10)), InetAddress.getLoopbackAddress()) }
        assertEquals(HelperAnswer.NotReached, helper.look())
        found = { throw java.net.UnknownHostException() }
        assertFalse(helper.wake(10_000))
        entered = ""
        assertFalse(helper.known())
        assertFalse(helper.wake(10_000))
        entered = "192.168.1.10"
        assertFalse(helper.known())
        assertFalse(helper.wake(10_000))
        assertTrue(asked.isEmpty() && requests.isEmpty())
        // The one of several that is Tailscale's is taken.
        entered = "laptop"
        found = { listOf(InetAddress.getLoopbackAddress(), laptop) }
        assertTrue(helper.wake(10_000))
    }

    @Test
    fun an_answer_that_ends_halfway_or_never_ends_is_strange() {
        val pieces = ArrayDeque(
            listOf(file("wake-answer").let { it.copyOf(it.size - 5) }, ByteArray(0), ByteArray(100_000) { 'x'.code.toByte() }),
        )
        laptop { socket ->
            try {
                socket.use { it.getOutputStream().write(pieces.removeFirst()) }
            } catch (e: IOException) {
                // Nobody reads the rest.
            }
        }
        repeat(3) { assertEquals(HelperAnswer.Strange, helper.look()) }
        assertEquals(3, requests.size)
    }

    @Test
    fun silence_ends_in_time() {
        laptop { finished.await(20, TimeUnit.SECONDS) }
        val start = System.nanoTime()
        assertFalse(helper.wake(400))
        val took = (System.nanoTime() - start) / 1_000_000
        assertTrue("$took ms", took in 300..3_000)
    }

    @Test
    fun an_answer_that_drips_in_ends_in_time_too() {
        laptop { socket ->
            try {
                while (true) {
                    socket.getOutputStream().write('H'.code)
                    Thread.sleep(50)
                }
            } catch (e: IOException) {
                // Given up, as it should be.
            }
        }
        val start = System.nanoTime()
        assertFalse(helper.wake(400))
        assertTrue((System.nanoTime() - start) / 1_000_000 < 3_000)
    }

    @Test
    fun a_name_that_is_looked_up_for_ever_ends_in_time() {
        found = { finished.await(20, TimeUnit.SECONDS); listOf(laptop) }
        val start = System.nanoTime()
        assertFalse(helper.wake(300))
        assertTrue((System.nanoTime() - start) / 1_000_000 < 3_000)
        finished.countDown()
        Thread.sleep(100)
        // Too late is too late: nothing is sent after the person was told no.
        assertTrue(asked.isEmpty())
    }

    @Test
    fun tailscale_is_the_vpn_in_use_with_an_address_of_its_range() {
        val app = RuntimeEnvironment.getApplication()
        val manager = app.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
        val network = manager.activeNetwork!!
        fun phone(transport: Int, address: String): Tunnel? {
            val can = ShadowNetworkCapabilities.newInstance()
            shadowOf(can).addTransportType(transport)
            shadowOf(manager).setNetworkCapabilities(network, can)
            val link = LinkProperties()
            link.setLinkAddresses(listOf(address(address)))
            shadowOf(manager).setLinkProperties(network, link)
            return AndroidTailscale(app)()
        }
        assertNotNull(phone(NetworkCapabilities.TRANSPORT_VPN, "100.101.102.105"))
        assertNull("another VPN", phone(NetworkCapabilities.TRANSPORT_VPN, "10.0.0.2"))
        assertNull("a phone company's own", phone(NetworkCapabilities.TRANSPORT_CELLULAR, "100.101.102.105"))
        shadowOf(manager).setDefaultNetworkActive(false)
        shadowOf(manager).setActiveNetworkInfo(null)
        assertNull("no network", AndroidTailscale(app)())
    }

    private fun address(ip: String): LinkAddress = LinkAddress::class.java
        .getConstructor(InetAddress::class.java, Int::class.javaPrimitiveType)
        .newInstance(InetAddress.getByName(ip), 32)
}
