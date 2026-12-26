package app.tether.phone

import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.junit4.ComposeContentTestRule
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar

/** Android's bars and keyboard, as the phone would report them, in dp. */
fun ComposeContentTestRule.insets(activity: ComponentActivity, navigation: Int, keyboard: Int = 0, status: Int = 0) {
    runOnUiThread {
        val view = activity.findViewById<ViewGroup>(android.R.id.content).getChildAt(0)
        fun px(dp: Int) = (dp * activity.resources.displayMetrics.density).toInt()
        val given = WindowInsetsCompat.Builder()
            .setInsets(WindowInsetsCompat.Type.statusBars(), Insets.of(0, px(status), 0, 0))
            .setInsets(WindowInsetsCompat.Type.navigationBars(), Insets.of(0, 0, 0, px(navigation)))
            .setInsets(WindowInsetsCompat.Type.ime(), Insets.of(0, 0, 0, px(keyboard)))
            .setVisible(WindowInsetsCompat.Type.ime(), keyboard > 0)
            .build()
        ViewCompat.dispatchApplyWindowInsets(view, given)
    }
    waitForIdle()
}

/** "Keys & mouse" between Android's bars, as the app has it: with the keyboard up, above that and without the tabs. */
@Composable
fun Phone(content: @Composable () -> Unit) {
    val typing = WindowInsets.ime.getBottom(LocalDensity.current) > 0
    val sides = WindowInsetsSides.Top + WindowInsetsSides.Horizontal
    val around = if (typing) sides + WindowInsetsSides.Bottom else sides
    Box(Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(around))) {
        WithBottomBar(Tab.Keys, {}, bar = !typing, content = content)
    }
}
