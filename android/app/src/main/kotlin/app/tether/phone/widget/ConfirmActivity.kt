package app.tether.phone.widget

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import app.tether.phone.TetherApp
import app.tether.phone.data.ThemeChoice
import app.tether.phone.link.Answers
import app.tether.phone.link.Command
import app.tether.phone.ui.ConfirmContent
import app.tether.phone.ui.home.Confirmation
import app.tether.phone.ui.home.confirmationFor
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.TetherTheme

/** "Are you sure?" for Restart and Shut down tapped on the widget. Not exported. */
class ConfirmActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val app = application as TetherApp
        val button = buttonOf(intent)
        val command = when (button) {
            WidgetButton.ShutDown -> Command.ShutDown
            WidgetButton.Restart -> Command.Restart
            else -> null
        }
        val name = app.store.record()?.let(Answers::pcName)
        val question = command?.let { confirmationFor(it, name ?: "the PC") }
        if (button == null || question == null || name == null || lockedOut(this)) {
            finish()
            return
        }
        // No pressing through something drawn on top of the question.
        window.decorView.filterTouchesWhenObscured = true
        val theme = app.settings.prefs.value.theme
        setContent {
            val dark = when (theme) {
                ThemeChoice.System -> isSystemInDarkTheme()
                ThemeChoice.Dark -> true
                ThemeChoice.Light -> false
            }
            TetherTheme(dark) {
                ConfirmCard(question, onCancel = ::finish) {
                    sendBroadcast(actionIntent(this, button, widgetOf(intent)))
                    finish()
                }
            }
        }
    }
}

@Composable
fun ConfirmCard(question: Confirmation, onCancel: () -> Unit, onConfirm: () -> Unit) {
    val colors = LocalColors.current
    val shape = RoundedCornerShape(28.dp)
    Column(
        Modifier
            .width(320.dp)
            .clip(shape)
            .background(colors.window)
            .border(1.dp, colors.line, shape)
            .verticalScroll(rememberScrollState())
            .padding(22.dp),
    ) {
        ConfirmContent(question.icon, question.question, question.loss, question.action, onCancel, onConfirm)
    }
}
