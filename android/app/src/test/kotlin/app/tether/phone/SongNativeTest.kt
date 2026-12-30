package app.tether.phone

import app.tether.phone.find.RingTarget
import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.Command
import app.tether.phone.link.NativeLink
import app.tether.phone.link.Song
import app.tether.phone.link.SongFeed
import app.tether.phone.link.SongNow
import app.tether.phone.link.SongPort
import app.tether.phone.sound.LinkSoundPort
import app.tether.phone.sound.SongDevice
import app.tether.phone.sound.SoundLoop
import app.tether.phone.sound.pictureId
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assume.assumeNotNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.GraphicsMode

/**
 * Songs both ways on the real core, against the pretend PC over loopback.
 * Runs only with `-PhostNativeTest=true`.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class SongNativeTest {
    @get:Rule val folder = TemporaryFolder()

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 10_000
        while (!met()) {
            check(System.currentTimeMillis() < end) { "not reached: $what" }
            Thread.sleep(20)
        }
    }

    @Test
    fun a_song_with_its_picture_goes_both_ways() {
        val program = System.getProperty("tether.fakePc")
        assumeNotNull(program)
        val pcFolder = folder.newFolder("pc")
        val fake = ProcessBuilder(program, "127.0.0.1", pcFolder.path).inheritIO().start()
        val link = NativeLink()
        var feed: SongFeed? = null
        var loop: SoundLoop? = null
        try {
            val qr = File(pcFolder, "qr.txt")
            until("the pretend PC") { qr.exists() && qr.length() > 0 }
            val identity = link.newIdentity()
            val record = (Answers.record(link.pair(identity, qr.readText().trim(), "Test phone")) as Answer.Ok).value
            fun open() = (Answers.open(link.open(identity, record)) as Answer.Ok).value.handle

            val port = object : SongPort {
                override fun open(): Answer<Long> = Answer.Ok(open())
                override fun wait(handle: Long, secs: Int, seen: Long): Answer<SongNow?> =
                    Answers.song(link.songWait(handle, secs, seen))
                override fun picture(handle: Long, id: String) = link.songPicture(handle, id)
                override fun cut(handle: Long) = link.cut(handle)
            }
            val shown = SongFeed(port, { 0 }).also { it.start() }
            feed = shown
            fun shows(title: String) = shown.ui.value?.let { it.song.title == title && it.picture?.width == 640 } == true
            until("the first song") { shows("Evening Ferry") }
            val hands = open()
            link.run(hands, Command.NextTrack.json())
            until("the next") { shows("Clay Hills") }
            link.run(hands, Command.PreviousTrack.json())
            until("the one before") { shows("Evening Ferry") }
            link.run(hands, Command.PlayPause.json())
            until("paused") { shown.ui.value?.song?.playing == false }

            val jpeg = javaClass.classLoader!!.getResourceAsStream("song/hills.jpg")!!.readBytes()
            val songs = object : SongDevice {
                override fun read() = Song("Clay Hills", "Orla", playing = true, positionMs = 1_000, picture = pictureId(jpeg))
                override fun picture() = jpeg
                override fun watch(owner: Any, changed: () -> Unit) {}
                override fun stopWatching(owner: Any) {}
            }
            loop = SoundLoop(
                LinkSoundPort(link), FakeSound(), { RingTarget(identity, record) }, { "one" }, { true },
                joinMs = 20, settleMs = 50, songs = songs,
            ).also { it.start() }
            val log = File(pcFolder, "songs.log")
            until("the picture") { log.exists() && log.readLines().any { it.startsWith("picture") } }
            // Only how long the words are.
            assertEquals("song 10 4 true true", log.readLines().first())
            assertEquals("picture ${jpeg.size}", log.readLines().first { it.startsWith("picture") })
        } finally {
            feed?.stop()
            loop?.stop()
            fake.destroy()
        }
    }
}
