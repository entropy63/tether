package app.tether.phone.ui.theme

import androidx.compose.runtime.Composable

/** Dark or Light, for the tests that need no more than one of them. */
@Composable
fun TetherTheme(dark: Boolean, content: @Composable () -> Unit) =
    TetherTheme(if (dark) DarkColors else LightColors, content)
