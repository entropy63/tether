package app.tether.phone

import android.view.ViewGroup
import android.view.WindowInsetsAnimation
import android.view.animation.LinearInterpolator
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.ComposeContentTestRule
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import app.tether.phone.ui.Tab
import app.tether.phone.ui.WithBottomBar
import app.tether.phone.ui.keyboardOpen

/** Android's bars and keyboard, as the phone would report them, in dp. */
fun ComposeContentTestRule.insets(
    activity: ComponentActivity, navigation: Int, keyboard: Int = 0, status: Int = 0, camera: Int = 0,
    /** A keyboard that floats over the page is there and takes nothing of its height. */
    floating: Boolean = false,
) {
    runOnUiThread {
        val view = activity.findViewById<ViewGroup>(android.R.id.content).getChildAt(0)
        fun px(dp: Int) = (dp * activity.resources.displayMetrics.density).toInt()
        val given = WindowInsetsCompat.Builder()
            .setInsets(WindowInsetsCompat.Type.statusBars(), Insets.of(0, px(status), 0, 0))
            .setInsets(WindowInsetsCompat.Type.navigationBars(), Insets.of(0, 0, 0, px(navigation)))
            // At the side: the phone lies down.
            .setInsets(WindowInsetsCompat.Type.displayCutout(), Insets.of(px(camera), 0, 0, 0))
            .setInsets(WindowInsetsCompat.Type.ime(), Insets.of(0, 0, 0, px(keyboard)))
            .setVisible(WindowInsetsCompat.Type.ime(), keyboard > 0 || floating)
            .build()
        ViewCompat.dispatchApplyWindowInsets(view, given)
    }
    waitForIdle()
}

/** "Keys" between Android's bars, as the app has it: with the keyboard up, above that and without the tabs. */
@Composable
fun Phone(content: @Composable () -> Unit) {
    val typing = keyboardOpen()
    val sides = WindowInsetsSides.Top + WindowInsetsSides.Horizontal
    val around = if (typing) sides + WindowInsetsSides.Bottom else sides
    Box(Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(around))) {
        WithBottomBar(Tab.Keys, {}, bar = !typing, content = content)
    }
}

/**
 * The phone's keyboard slides from one height to another as Android tells it: first where it
 * will end, then every step of the way. [each] is called after every step.
 */
fun ComposeContentTestRule.slide(
    activity: ComponentActivity, from: Int, to: Int, navigation: Int = 0, status: Int = 0, each: (keyboard: Int) -> Unit = {},
) {
    val view = activity.findViewById<ViewGroup>(android.R.id.content).getChildAt(0)
    fun px(dp: Int) = (dp * activity.resources.displayMetrics.density).toInt()
    fun at(keyboard: Int) = WindowInsetsCompat.Builder()
        .setInsets(WindowInsetsCompat.Type.statusBars(), Insets.of(0, px(status), 0, 0))
        .setInsets(WindowInsetsCompat.Type.navigationBars(), Insets.of(0, 0, 0, px(navigation)))
        .setInsets(WindowInsetsCompat.Type.ime(), Insets.of(0, 0, 0, px(keyboard)))
        .setVisible(WindowInsetsCompat.Type.ime(), to > 0)
        .build().toWindowInsets()!!
    val sliding = WindowInsetsAnimation(android.view.WindowInsets.Type.ime(), LinearInterpolator(), 285)
    runOnUiThread {
        view.dispatchWindowInsetsAnimationPrepare(sliding)
        view.dispatchApplyWindowInsets(at(to))
        view.dispatchWindowInsetsAnimationStart(
            sliding,
            WindowInsetsAnimation.Bounds(android.graphics.Insets.NONE, android.graphics.Insets.of(0, 0, 0, px(maxOf(from, to)))),
        )
    }
    waitForIdle()
    each(from)
    // The first step has no height yet, with a keyboard that is said to be there.
    for (step in 0..10) {
        val now = from + (to - from) * step / 10
        runOnUiThread {
            sliding.fraction = step / 10f
            view.dispatchWindowInsetsAnimationProgress(at(now), listOf(sliding))
        }
        waitForIdle()
        each(now)
    }
    runOnUiThread { view.dispatchWindowInsetsAnimationEnd(sliding) }
    waitForIdle()
    each(to)
}
