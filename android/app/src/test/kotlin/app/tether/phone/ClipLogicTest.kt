package app.tether.phone

import app.tether.phone.clip.ClipAccess
import app.tether.phone.clip.ClipKind
import app.tether.phone.clip.ClipTab
import app.tether.phone.clip.SyncStatus
import app.tether.phone.ui.clip.CheckResult
import app.tether.phone.ui.clip.DOTS
import app.tether.phone.ui.clip.Gate
import app.tether.phone.ui.clip.HistoryLock
import app.tether.phone.ui.clip.Selection
import app.tether.phone.ui.clip.SetupItem
import app.tether.phone.ui.clip.ago
import app.tether.phone.ui.clip.canTransfer
import app.tether.phone.ui.clip.chip
import app.tether.phone.ui.clip.gate
import app.tether.phone.ui.clip.rowText
import app.tether.phone.ui.clip.setupItems
import app.tether.phone.ui.clip.sizeText
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.ZoneId
import java.util.Locale

class ClipLogicTest {
    private val utc = ZoneId.of("UTC")

    private fun since(millis: Long) = ago(CLIP_NOW - millis, CLIP_NOW, utc, Locale.UK)

    @Test
    fun how_long_ago() {
        assertEquals("just now", since(59_000))
        assertEquals("just now", since(-5_000))
        assertEquals("2 min ago", since(2 * 60_000))
        assertEquals("13 h ago", since(13 * 3_600_000L))
        // 15 hours before 14:05 is the day before.
        assertEquals("yesterday", since(15 * 3_600_000L))
        assertEquals("6 days ago", since(6 * 86_400_000L))
        assertEquals("18 Dec", since(7 * 86_400_000L))
        assertEquals("25 Dec 2025", since(365 * 86_400_000L))
    }

    @Test
    fun sizes() {
        assertEquals("900 B", sizeText(900))
        assertEquals("214 KB", sizeText(219_000))
        assertEquals("1.2 MB", sizeText(1_258_000))
        assertEquals("14 MB", sizeText(14_680_000))
        assertEquals("1 MB", sizeText(1_048_575))
        assertEquals("3 GB", sizeText(3L * 1024 * 1024 * 1024))
    }

    private fun text(id: String, tab: ClipTab = ClipTab.History, dots: Boolean = true, shown: String? = null) =
        rowText((SampleClips + SampleSaved).first { it.id == id }, tab, dots, shown, CLIP_NOW, utc, Locale.UK)

    @Test
    fun rows_say_what_and_where_from() {
        assertEquals("github.com/example/tether/releases/tag/v0.2.0", text("link").title)
        assertEquals("PC · 2 min ago", text("link").meta)
        assertNull(text("link").tag)
        assertEquals("Picture", text("shot").title)
        assertEquals("Phone · 1 h ago · 1.2 MB", text("shot").meta)
        assertEquals("On PC · 1 h ago · 214 KB", text("invoice").meta)
        assertEquals("PC · yesterday · 14 MB · in Download/Tether", text("video").meta)
        val several = clip("f", "a.txt, b.txt", ClipKind.File, bytes = 2048, files = 2)
        assertEquals("PC · 2 min ago · 2 files · 2 KB · in Download/Tether", rowText(several, ClipTab.History, true, null, CLIP_NOW, utc).meta)
        val elsewhere = clip("g", "a.mp3", ClipKind.File, bytes = 2048, folder = "Music/PC")
        assertEquals("PC · 2 min ago · 2 KB · in Music/PC", rowText(elsewhere, ClipTab.History, true, null, CLIP_NOW, utc).meta)
        val other = clip("t", "a.pdf", ClipKind.File, bytes = 2048, from = "Tab S8")
        assertEquals(
            "Tab S8 · 2 min ago · 2 KB · in Download/Tether",
            rowText(other, ClipTab.History, true, null, CLIP_NOW, utc).meta,
        )
        val picture = clip("p", "", ClipKind.Photo, width = 800, height = 600)
        assertEquals("PC · 2 min ago · 800 × 600", rowText(picture, ClipTab.History, true, null, CLIP_NOW, utc).meta)
    }

    @Test
    fun a_private_copy_is_dots_until_it_may_be_seen() {
        val hidden = text("password")
        assertEquals(DOTS, hidden.title)
        assertEquals("Password", hidden.tag)
        assertTrue(hidden.hidden)
        val shown = text("password", shown = "secret")
        assertEquals("secret", shown.title)
        assertFalse(shown.hidden)
        assertEquals("secret", text("password", dots = false, shown = "secret").title)
        // Dots off, content not read yet: nothing to show, and no dots either.
        assertEquals("Private copy", text("password", dots = false).title)
    }

    @Test
    fun a_saved_text_goes_by_its_name() {
        val named = text("address", ClipTab.Saved)
        assertEquals("Home address", named.title)
        assertEquals("12 Example Street, Sampletown", named.meta)
        // In History it is the text itself.
        assertEquals("12 Example Street, Sampletown", text("address").title)
    }

    private fun item(id: String) = SampleClips.first { it.id == id }

    @Test
    fun texts_are_copied_in_the_order_they_were_ticked() {
        var ticked = Selection().toggle(item("meeting")).toggle(item("link"))
        assertEquals(listOf("meeting", "link"), ticked.copyIds)
        assertEquals(1, ticked.number("meeting"))
        assertEquals(2, ticked.number("link"))
        assertEquals("Copy 2 together", ticked.copyLabel)
        // Unticking closes the gap.
        ticked = ticked.toggle(item("meeting"))
        assertEquals(1, ticked.number("link"))
        assertEquals("Copy", ticked.copyLabel)
    }

    @Test
    fun only_texts_go_together() {
        val mixed = Selection().toggle(item("shot")).toggle(item("link")).toggle(item("meeting"))
        assertNull(mixed.number("shot"))
        assertEquals(1, mixed.number("link"))
        assertEquals(listOf("link", "meeting"), mixed.copyIds)
        assertEquals("Copy 2 texts together", mixed.copyLabel)
        // One picture alone can be copied; two cannot.
        assertEquals("Copy", Selection().toggle(item("shot")).copyLabel)
        assertNull(Selection().toggle(item("shot")).toggle(item("video")).copyLabel)
        // Something still on the PC cannot be copied.
        assertNull(Selection().toggle(item("invoice")).copyLabel)
        assertEquals(listOf("link", "meeting"), mixed.keepIds)
        assertEquals(listOf("link"), mixed.only(setOf("link")).copyIds)
    }

    @Test
    fun the_lock_asks_once_by_itself_and_again_on_the_button() {
        val lock = HistoryLock()
        assertTrue(lock.startAsking(auto = true))
        // Still up: not a second box.
        assertFalse(lock.startAsking(auto = true))
        lock.answered(CheckResult.Cancelled)
        assertFalse(lock.unlocked)
        assertFalse(lock.startAsking(auto = true))
        assertTrue(lock.startAsking(auto = false))
        lock.answered(CheckResult.Passed)
        assertTrue(lock.unlocked)
        assertFalse(lock.startAsking(auto = true))
    }

    @Test
    fun it_locks_again_when_the_app_leaves_the_screen() {
        val lock = HistoryLock()
        lock.startAsking(auto = true)
        lock.answered(CheckResult.Passed)
        lock.leftTab()
        assertTrue("going to Home and back does not ask", lock.unlocked)
        lock.leftForeground()
        assertFalse(lock.unlocked)
        assertTrue(lock.startAsking(auto = true))
        // Android took the box away: that was not a "no".
        lock.answered(CheckResult.Interrupted)
        assertTrue(lock.startAsking(auto = true))
        lock.answered(CheckResult.Cancelled)
        lock.leftTab()
        assertTrue("coming back to the tab asks again", lock.startAsking(auto = true))
    }

    @Test
    fun when_the_history_is_behind_the_lock() {
        assertEquals(Gate.Locked, gate(lockHistory = true, hasScreenLock = true, unlocked = false))
        assertEquals(Gate.Open, gate(lockHistory = true, hasScreenLock = true, unlocked = true))
        assertEquals(Gate.Open, gate(lockHistory = false, hasScreenLock = true, unlocked = false))
        assertEquals(Gate.NoScreenLock, gate(lockHistory = true, hasScreenLock = false, unlocked = false))
    }

    @Test
    fun the_setup_card_lists_only_what_is_missing() {
        assertEquals(emptyList<SetupItem>(), setupItems(Allowed))
        assertEquals(
            listOf(SetupItem.Noticer, SetupItem.ReadLogs, SetupItem.Overlay, SetupItem.Battery, SetupItem.Notifications),
            setupItems(ClipAccess(false, false, false, false, false)),
        )
        // Asking for log access again only makes sense once adb has given it.
        assertEquals(listOf(SetupItem.LogAgain, SetupItem.Noticer), setupItems(Allowed.copy(logsFlowing = false)))
        // With the accessibility service on, nothing about the log is asked.
        assertEquals(emptyList<SetupItem>(), setupItems(Allowed.copy(logsFlowing = false, noticing = true)))
        assertEquals(
            emptyList<SetupItem>(),
            setupItems(Allowed.copy(readLogsGranted = false, logsFlowing = false, noticing = true)),
        )
        assertEquals(listOf(SetupItem.Battery), setupItems(Allowed.copy(batteryExempt = false)))
    }

    @Test
    fun the_chip_says_where_sync_stands() {
        assertEquals(
            listOf(
                "Sync off", "No access", "Not paired", "Waiting", "Connecting", "Synced", "Off on PC", "Update needed",
                "Locked",
            ),
            SyncStatus.entries.map { chip(it).text },
        )
        assertTrue(canTransfer(SyncStatus.Synced))
        assertFalse(canTransfer(SyncStatus.Off))
        assertFalse(canTransfer(SyncStatus.OffOnPc))
    }
}
