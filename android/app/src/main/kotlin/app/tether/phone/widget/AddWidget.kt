package app.tether.phone.widget

import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context

private fun provider(context: Context) = ComponentName(context, TetherWidget::class.java)

/**
 * Asks the home screen to take the widget, which brings up Android's own box. `false` if
 * it cannot or would not; `true` is no promise that the box appears.
 */
fun requestWidget(context: Context): Boolean = runCatching {
    val manager = context.getSystemService(AppWidgetManager::class.java)
    manager != null && manager.isRequestPinAppWidgetSupported &&
        manager.requestPinAppWidget(provider(context), null, null)
}.getOrDefault(false)

/** How many of Tether's widgets are on the home screen. */
fun widgetsPlaced(context: Context): Int = runCatching {
    context.getSystemService(AppWidgetManager::class.java)?.getAppWidgetIds(provider(context))?.size
}.getOrNull() ?: 0
