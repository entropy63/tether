package app.tether.phone.widget

import android.appwidget.AppWidgetManager
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.isSystemInDarkTheme
import app.tether.phone.TetherApp
import app.tether.phone.data.ThemeChoice
import app.tether.phone.ui.theme.TetherTheme

/**
 * The home screen opens this when a small widget is added, and to change one. It is
 * exported because the home screen is another app: it acts only on one of Tether's own
 * widgets, and changes nothing unless the person presses the button.
 */
class PickActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val app = application as TetherApp
        val id = intent.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
        val kind = SmallWidgets.kindOf(this, id)
        val result = Intent().putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, id)
        // Backing out of a new widget takes it off the home screen again.
        setResult(RESULT_CANCELED, result)
        if (kind == null) {
            finish()
            return
        }
        window.decorView.filterTouchesWhenObscured = true
        val theme = app.settings.prefs.value.theme
        setContent {
            val dark = when (theme) {
                ThemeChoice.System -> isSystemInDarkTheme()
                ThemeChoice.Dark -> true
                ThemeChoice.Light -> false
            }
            TetherTheme(dark) {
                PickCard(kind, SmallWidgets.buttons(app, id, kind), "Save", onCancel = ::finish) { chosen ->
                    SmallWidgets.choose(app, id, chosen)
                    setResult(RESULT_OK, result)
                    finish()
                }
            }
        }
    }
}
