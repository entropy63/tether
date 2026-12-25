package app.tether.phone

import app.tether.phone.find.RingTarget
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.NativeLink
import app.tether.phone.sound.LinkSoundPort
import app.tether.phone.sound.MediaAction
import app.tether.phone.sound.PhoneMedia
import app.tether.phone.sound.SoundLoop
import org.junit.Assert.assertEquals
import org.junit.Assume.assumeNotNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.File

/**
 * The sound loop on the real core, against the pretend PC over loopback.
 * Runs only with `-PhostNativeTest=true`.
 */
@RunWith(RobolectricTestRunner::class)
class SoundNativeTest {
    @get:Rule val folder = TemporaryFolder()

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 10_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what" }
            Thread.sleep(20)
        }
    }

    @Test
    fun the_pc_is_told_the_sound_and_its_actions_are_done() {
        val program = System.getProperty("tether.fakePc")
        assumeNotNull(program)
        val pcFolder = folder.newFolder("pc")
        val fake = ProcessBuilder(program, "127.0.0.1", pcFolder.path).inheritIO().start()
        val link = NativeLink()
        val sound = FakeSound()
        var loop: SoundLoop? = null
        try {
            val qr = File(pcFolder, "qr.txt")
            until("the pretend PC") { qr.exists() && qr.length() > 0 }
            val identity = link.newIdentity()
            val record = (Answers.record(link.pair(identity, qr.readText().trim(), "Test phone")) as Answer.Ok).value
            loop = SoundLoop(
                LinkSoundPort(link), sound,
                target = { RingTarget(identity, record) },
                stamp = { "one" },
                allowed = { true },
                joinMs = 20,
                settleMs = 50,
            ).also { it.start() }

            val log = File(pcFolder, "media.log")
            until("the actions") { sound.applied.size == 3 }
            assertEquals(
                listOf(MediaAction.PlayPause, MediaAction.SetVolume(35), MediaAction.SetMuted(true)),
                sound.applied.toList(),
            )
            // First what it was, then what the PC's own request made of it.
            until("both reports") { log.exists() && log.readLines().size >= 2 }
            assertEquals(
                listOf(PhoneMedia(40, muted = false, playing = true), PhoneMedia(35, muted = false, playing = true))
                    .map { """{"volume":${it.volume},"muted":${it.muted},"playing":${it.playing}}""" },
                log.readLines().take(2),
            )

            // Switched off: the wait is hung up, and the PC notices long before its 120 seconds.
            Thread.sleep(500)
            loop?.stop()
            until("the PC to notice") { log.readLines().last() == "gone" }
        } finally {
            loop?.stop()
            fake.destroy()
        }
    }
}
