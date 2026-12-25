package app.tether.phone

import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.junit4.ComposeContentTestRule
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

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
