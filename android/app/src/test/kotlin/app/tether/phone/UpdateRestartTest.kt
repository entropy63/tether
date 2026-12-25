package app.tether.phone

import android.appwidget.AppWidgetManager
import app.tether.phone.clip.ClipService
import app.tether.phone.widget.OneWidget
import app.tether.phone.widget.TetherWidget
import app.tether.phone.widget.TwoWidget
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf

/**
 * After an update Android can drop the broadcast that restarts sync (it did on a real
 * phone). The widgets are still redrawn then, so they start it too.
 */
@RunWith(RobolectricTestRunner::class)
class UpdateRestartTest {
    private val app get() = RuntimeEnvironment.getApplication() as TetherApp
    private val manager get() = app.getSystemService(AppWidgetManager::class.java)

    private fun started(): String? = shadowOf(app).nextStartedService?.component?.className

    @Test
    fun a_widget_being_redrawn_starts_sync() {
        listOf(TetherWidget(), OneWidget(), TwoWidget()).forEach { widget ->
            shadowOf(app).clearStartedServices()
            widget.onUpdate(app, manager, IntArray(0))
            assertEquals(widget.javaClass.simpleName, ClipService::class.java.name, started())
        }
    }

    @Test
    fun not_when_sync_is_switched_off() {
        app.settings.setSync(false)
        shadowOf(app).clearStartedServices()
        TetherWidget().onUpdate(app, manager, IntArray(0))
        OneWidget().onUpdate(app, manager, IntArray(0))
        assertNull(started())
    }
}
