package app.tether.phone

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import app.tether.phone.link.Answer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Not a test of its own: it pairs the installed app with the pretend PC, camera
 * left out, for the clipboard run that `ci/clip-emulator.py` then drives from outside.
 * What it stores stays when the app is replaced by the release build.
 */
@RunWith(AndroidJUnit4::class)
class ClipPairing {
    @Test
    fun pair_the_installed_app() {
        val qr = InstrumentationRegistry.getArguments().getString("clipQr")?.trim()
        assumeTrue("no \"clipQr\" argument", !qr.isNullOrEmpty())
        val app = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as TetherApp
        val text = String(android.util.Base64.decode(qr, android.util.Base64.DEFAULT)).trim()
        val answer = runBlocking { withContext(Dispatchers.Main) { app.repository.pair(text, "Emulator") } }
        assertTrue("not paired: $answer", answer is Answer.Ok)
    }
}
