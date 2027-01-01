package app.tether.phone

import app.tether.phone.link.Dialer
import app.tether.phone.link.Link
import app.tether.phone.link.Network
import app.tether.phone.link.isAwayAddress
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** Which way to the PC is tried, on which network. The PC has a home and an away address. */
@RunWith(RobolectricTestRunner::class)
class DialerTest {
    private val record = """{"pc":"ab","name":"PC","addresses":["192.168.1.10"],"away":["100.100.1.2"]}"""
    private val homeOnly = """{"pc":"ab","name":"PC","addresses":["192.168.1.10"]}"""

    private class Phone : Network {
        var wifi = true
        var mobile = true
        var atHome = true
        var vpn = false
        /** What the sockets of the next call would be made on. */
        var bound = "default"
        override fun useWifi() = wifi.also { bound = if (it) "wifi" else "default" }
        override fun useDefault() {
            bound = "default"
        }
        override fun online() = wifi || mobile
        override fun vpn() = vpn
        override fun near(addresses: List<String>) = atHome
        override fun watch(onChange: () -> Unit) = Unit
        override fun stopWatching() = Unit
    }

    private val phone = Phone()
    private var front = true
    private var typed = ""
    /** Where the pretend PC answers. */
    private var homeUp = true
    private var awayUp = true
    private val tried = mutableListOf<String>()

    private val link = object : Link by NoLink {
        override fun dial(identity: ByteArray, record: String, home: Boolean, away: Boolean, typed: String): String {
            val way = listOfNotNull("home".takeIf { home }, "away".takeIf { away }).joinToString("+")
            tried += "$way on ${phone.bound}"
            val reached = home && homeUp && phone.atHome && phone.wifi || away && awayUp
            return if (reached) """{"ok":{"handle":1,"record":{}}}""" else """{"error":"unreachable"}"""
        }
        override fun wake(record: String) = """{"ok":null}""".also { tried += "wake on ${phone.bound}" }
    }

    private val dialer = Dialer(link, phone, typed = { typed }, inFront = { front })

    private fun open(with: String = record): String {
        tried.clear()
        val answer = dialer.open(ByteArray(1), with)
        return if ("\"ok\"" in answer) "ok" else answer.substringAfter("\"error\":\"").substringBefore('"')
    }

    @Test
    fun at_home_only_the_home_address_is_needed() {
        assertEquals("ok", open())
        assertEquals(listOf("home on wifi"), tried)
    }

    @Test
    fun home_first_and_away_when_home_does_not_answer() {
        homeUp = false
        assertEquals("ok", open())
        assertEquals(listOf("home on wifi", "away on default"), tried)
    }

    @Test
    fun a_vpn_gets_the_home_address_a_second_try() {
        homeUp = false
        phone.vpn = true
        open()
        assertEquals(listOf("home on wifi", "home+away on default"), tried)
    }

    @Test
    fun on_mobile_data_only_the_away_address_is_tried() {
        phone.wifi = false
        phone.atHome = false
        assertEquals("ok", open())
        assertEquals(listOf("away on default"), tried)
    }

    @Test
    fun an_address_entered_by_hand_is_enough() {
        phone.wifi = false
        typed = "my-pc"
        assertEquals("ok", open(homeOnly))
        assertEquals(listOf("away on default"), tried)
    }

    @Test
    fun with_no_network_or_no_way_nothing_is_tried() {
        phone.wifi = false
        phone.mobile = false
        assertEquals("no_network", open())
        phone.mobile = true
        assertEquals("no_away", open(homeOnly))
        assertTrue(tried.isEmpty())
    }

    @Test
    fun another_wifi_tries_away_first_and_home_only_with_the_app_open() {
        phone.atHome = false
        assertEquals("ok", open())
        assertEquals(listOf("away on default"), tried)
        awayUp = false
        assertEquals("unreachable", open())
        assertEquals(listOf("away on default", "home on wifi"), tried)
        front = false
        assertEquals("unreachable", open())
        assertEquals(listOf("away on default"), tried)
        assertEquals("no_away", open(homeOnly))
        assertTrue(tried.isEmpty())
    }

    @Test
    fun wake_is_only_sent_from_home_and_says_so_elsewhere() {
        assertTrue("\"ok\"" in dialer.wake(record))
        phone.atHome = false
        assertTrue("not_home" in dialer.wake(record))
        phone.wifi = false
        assertTrue("not_home" in dialer.wake(record))
        assertEquals(listOf("wake on wifi"), tried)
    }

    @Test
    fun wake_away_from_home_does_not_wait_for_a_call_under_way() {
        phone.atHome = false
        val (begun, over) = CountDownLatch(1) to CountDownLatch(1)
        val slow = Dialer(
            object : Link by NoLink {
                override fun dial(identity: ByteArray, record: String, home: Boolean, away: Boolean, typed: String): String {
                    begun.countDown()
                    over.await(20, TimeUnit.SECONDS)
                    return """{"error":"unreachable"}"""
                }
            },
            phone, inFront = { false },
        )
        val call = thread { slow.open(ByteArray(1), record) }
        begun.await(20, TimeUnit.SECONDS)
        assertTrue("not_home" in slow.wake(record))
        assertTrue(call.isAlive)
        over.countDown()
        call.join()
    }

    @Test
    fun the_camera_goes_home_or_nowhere() {
        fun camera(): String {
            tried.clear()
            val answer = dialer.openHome(ByteArray(1), record)
            return if ("\"ok\"" in answer) "ok" else answer.substringAfter("\"error\":\"").substringBefore('"')
        }
        typed = "my-pc"
        phone.vpn = true
        assertEquals("ok", camera())
        assertEquals(listOf("home on wifi"), tried)
        // The PC is off: nothing else is tried.
        homeUp = false
        assertEquals("unreachable", camera())
        assertEquals(listOf("home on wifi"), tried)
        // Another Wi-Fi, also with Tether on the screen.
        phone.atHome = false
        assertEquals("not_home", camera())
        assertTrue(tried.isEmpty())
        // Mobile data.
        phone.atHome = true
        phone.wifi = false
        assertEquals("not_home", camera())
        assertTrue(tried.isEmpty())
    }

    @Test
    fun only_tailscale_addresses_and_names_can_be_entered() {
        for (ok in listOf("100.64.0.1", "100.127.255.254", "my-pc", "my-pc.tail1234.ts.net")) {
            assertTrue(ok, isAwayAddress(ok))
        }
        for (bad in listOf("", "192.168.1.2", "100.128.0.1", "100.064.0.1", "1234", "a b", "pc:80", "http://pc", "-pc")) {
            assertFalse(bad, isAwayAddress(bad))
        }
    }
}

/** Calls that no test here makes. */
private object NoLink : Link {
    override fun newIdentity() = error("unused")
    override fun pair(identity: ByteArray, qr: String, phoneName: String) = error("unused")
    override fun open(identity: ByteArray, record: String) = error("unused")
    override fun state(handle: Long) = error("unused")
    override fun run(handle: Long, command: String) = error("unused")
    override fun input(handle: Long, events: String) = error("unused")
    override fun stats(handle: Long) = error("unused")
    override fun waitRing(handle: Long, secs: Int, seen: Long) = error("unused")
    override fun mediaReport(handle: Long, media: String) = error("unused")
    override fun mediaWait(handle: Long, secs: Int) = error("unused")
    override fun mixerWait(handle: Long, secs: Int, seen: Long) = error("unused")
    override fun apps(handle: Long, seen: Long) = error("unused")
    override fun appIcons(handle: Long, ids: String) = error("unused")
    override fun close(handle: Long) = Unit
    override fun cut(handle: Long) = Unit
    override fun wake(record: String) = error("unused")
}
