package app.tether.phone.ui.theme

import android.content.res.Resources
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.compose.ui.graphics.toArgb
import app.tether.phone.R

/**
 * What Android draws around the page: the icons in its bars, the window behind it, and the
 * picture shown while Tether starts the next time. Android's own themes know only a day and
 * a night, so Black has to be said.
 */
fun ComponentActivity.dress(colors: TetherColors) {
    val bars = SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT) { colors.dark }
    enableEdgeToEdge(statusBarStyle = bars, navigationBarStyle = bars)
    window.setBackgroundDrawable(ColorDrawable(colors.window.toArgb()))
    splashScreen.setSplashScreenTheme(if (colors == BlackColors) R.style.Theme_Tether_Black else Resources.ID_NULL)
}
