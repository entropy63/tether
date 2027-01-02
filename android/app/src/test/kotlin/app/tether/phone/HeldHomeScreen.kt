package app.tether.phone

import android.appwidget.AppWidgetManager
import android.widget.RemoteViews
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.shadows.ShadowAppWidgetManager

/** Robolectric's home screen, where a test can do something [before] a widget that was made is shown. */
@Implements(AppWidgetManager::class)
class HeldHomeScreen : ShadowAppWidgetManager() {
    @Implementation
    public override fun updateAppWidget(appWidgetIds: IntArray, views: RemoteViews) {
        before()
        super.updateAppWidget(appWidgetIds, views)
    }

    companion object {
        @Volatile var before: () -> Unit = {}
    }
}
