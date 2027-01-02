package app.tether.phone

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import app.tether.phone.quick.QuickTile
import app.tether.phone.ui.StopWords
import app.tether.phone.ui.ThisDevice
import app.tether.phone.ui.home.HomeBox
import app.tether.phone.ui.isTablet
import app.tether.phone.ui.screen.WhyFit
import app.tether.phone.ui.settings.AddDevice
import app.tether.phone.widget.WidgetButton
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/** What Tether calls the device it runs on. */
@RunWith(RobolectricTestRunner::class)
class ThisDeviceTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()

    @Test
    fun a_tablet_begins_at_600() {
        assertFalse(isTablet(599.9f))
        assertTrue(isTablet(600f))
    }

    @Test
    @Config(qualifiers = "w384dp-h824dp-port-xxhdpi")
    fun a_phone_is_called_phone_also_when_it_lies() {
        assertEquals("phone", ThisDevice.word)
        RuntimeEnvironment.setQualifiers("w824dp-h384dp-land-xxhdpi")
        assertEquals("phone", ThisDevice.word)
        assertEquals("Phone sound", HomeBox.PhoneSound.label)
        assertEquals("Pause phone sound", WidgetButton.PhoneSound.label)
        assertEquals("Phone audio", QuickTile.Audio.name(context))
        assertEquals("Phone audio", context.getString(QuickTile.Audio.label))
        assertTrue("on this phone." in StopWords.KEPT)
    }

    @Test
    @Config(qualifiers = "w1318dp-h824dp-land-xhdpi")
    fun a_tablet_is_called_tablet_everywhere() {
        assertEquals("tablet", ThisDevice.word)
        assertEquals("Tablet sound", HomeBox.PhoneSound.label)
        assertEquals("Pause tablet sound", WidgetButton.PhoneSound.label)
        assertEquals("Tablet audio", QuickTile.Audio.name(context))
        assertEquals("Tablet audio", context.getString(QuickTile.Audio.label))
        assertTrue("on this tablet." in StopWords.KEPT)
        // The PC's own name for it stays.
        assertTrue("Find my phone" in StopWords.loss(downloads = false, camera = false))
        for (all in listOf(WhyFit.entries.map { it.words }, AddDevice.entries.map { it.text })) {
            all.forEach { assertFalse(it, "phone" in it || "%" in it) }
        }
    }

    @Test
    @Config(qualifiers = "w360dp-h800dp-port-xhdpi")
    fun unfolded_it_becomes_a_tablet() {
        assertFalse(ThisDevice.tablet)
        RuntimeEnvironment.setQualifiers("w840dp-h700dp-land-xhdpi")
        // As Android does, and Robolectric does not.
        RuntimeEnvironment.getApplication().run { onConfigurationChanged(resources.configuration) }
        assertTrue(ThisDevice.tablet)
    }
}
