package app.tether.phone

import android.app.Notification
import android.app.NotificationManager
import android.content.Intent
import android.service.quicksettings.Tile
import app.tether.phone.clip.Notices
import app.tether.phone.clip.SyncStatus
import app.tether.phone.link.Command
import app.tether.phone.link.OnceResult
import app.tether.phone.link.PcState
import app.tether.phone.quick.Audio
import app.tether.phone.quick.QuickSwitches
import app.tether.phone.quick.SwitchReceiver
import app.tether.phone.quick.audioFace
import app.tether.phone.quick.syncFace
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf

@RunWith(RobolectricTestRunner::class)
class QuickSwitchTest {
    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private val sent = mutableListOf<Command>()

    /** A PC that answers: [paused] as its state says it, `null` with no phone chosen there. */
    private fun switches(paused: Boolean?, away: Boolean = false, refuses: Boolean = false) = QuickSwitches(
        syncOn = { true },
        setSync = {},
        once = { _, pick ->
            if (away) {
                OnceResult.Unreachable
            } else {
                val command = pick(PcState(phoneAudioPaused = paused))
                command?.let { sent += it }
                if (command == null || refuses) OnceResult.CannotDo else OnceResult.Done
            }
        },
    )

    private fun audio(switches: QuickSwitches, turn: Boolean? = null) = runBlocking { switches.audio(turn) }

    @Test
    fun looking_sends_nothing_and_says_what_the_pc_says() {
        assertEquals(Audio.On, audio(switches(paused = false)))
        assertEquals(Audio.Off, audio(switches(paused = true)))
        assertEquals(Audio.NotSetUp, audio(switches(paused = null)))
        assertEquals(Audio.Away, audio(switches(paused = false, away = true)))
        assertTrue(sent.isEmpty())
    }

    @Test
    fun switching_off_pauses_on_the_pc_and_on_resumes() {
        assertEquals(Audio.Off, audio(switches(paused = false), turn = false))
        assertEquals(Audio.On, audio(switches(paused = true), turn = true))
        assertEquals(
            listOf<Command>(Command.SetPhoneAudioPaused(true), Command.SetPhoneAudioPaused(false)),
            sent,
        )
    }

    @Test
    fun an_out_of_date_button_cannot_do_the_opposite() {
        // The button still says "Audio off", but it already is.
        assertEquals(Audio.Off, audio(switches(paused = true), turn = false))
        assertEquals(listOf<Command>(Command.SetPhoneAudioPaused(true)), sent)
    }

    @Test
    fun a_pc_that_refuses_or_has_no_phone_is_shown_as_it_is() {
        assertEquals(Audio.On, audio(switches(paused = false, refuses = true), turn = false))
        assertEquals(Audio.NotSetUp, audio(switches(paused = null), turn = true))
    }

    @Test
    fun a_tile_is_lit_only_when_on_and_greyed_when_the_pc_cannot_say() {
        assertEquals(Tile.STATE_ACTIVE, audioFace(Audio.On).state)
        assertEquals(Tile.STATE_INACTIVE, audioFace(Audio.Off).state)
        for (unknown in listOf(Audio.Away, Audio.NotSetUp, null)) {
            assertEquals(Tile.STATE_UNAVAILABLE, audioFace(unknown).state)
        }
        assertEquals("PC not reachable", audioFace(Audio.Away).says)
        assertEquals(Tile.STATE_ACTIVE, syncFace(true).state)
        assertEquals("Off", syncFace(false).says)
    }

    private fun labels(notification: Notification) = notification.actions.orEmpty().map { it.title.toString() }

    @Test
    fun the_running_notification_has_both_switches_once_the_pc_has_said() {
        val notices = Notices(app)
        assertEquals(listOf("Hide", "Sync off", "Audio off"), labels(notices.service(SyncStatus.Synced, audioOn = true)))
        assertEquals(listOf("Hide", "Sync off", "Audio on"), labels(notices.service(SyncStatus.Synced, audioOn = false)))
        assertEquals(listOf("Hide", "Sync off"), labels(notices.service(SyncStatus.Synced, audioOn = null)))
        // Away, what was last said may be old.
        assertEquals(listOf("Hide", "Sync off"), labels(notices.service(SyncStatus.Waiting, audioOn = true)))
    }

    @Test
    fun a_locked_phone_is_unlocked_before_either_button_acts() {
        val notification = Notices(app).service(SyncStatus.Synced, audioOn = true)
        assertEquals(listOf("Sync off", "Audio off"), notification.actions.filter { it.isAuthenticationRequired }.map { it.title })
    }

    @Test
    fun switching_sync_off_from_the_notification_leaves_the_way_back() {
        SwitchReceiver().onReceive(app, Intent(SwitchReceiver.SYNC_OFF))
        assertEquals(false, app.settings.prefs.value.sync)
        val left = shadowOf(app.getSystemService(NotificationManager::class.java)).getNotification(Notices.OFF_ID)
        assertEquals("Clipboard sync is off", left.extras.getString(Notification.EXTRA_TITLE))
        assertEquals("Sync on", labels(left).first())
        SwitchReceiver().onReceive(app, Intent(SwitchReceiver.SYNC_ON))
        assertEquals(true, app.settings.prefs.value.sync)
    }
}
