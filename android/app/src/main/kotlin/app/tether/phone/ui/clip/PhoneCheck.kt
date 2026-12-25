package app.tether.phone.ui.clip

import android.app.KeyguardManager
import android.content.Context
import android.hardware.biometrics.BiometricManager.Authenticators
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import android.view.WindowManager
import androidx.activity.compose.LocalActivity
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext

/** The fingerprint, or the screen lock in its place. Tests use a stand-in. */
interface PhoneCheck {
    /** There is a screen lock to check against. */
    val available: Boolean

    fun ask(title: String, done: (CheckResult) -> Unit)
}

/** Android's own box, so no library and no copy of anyone's PIN screen. */
private class SystemCheck(private val context: Context) : PhoneCheck {
    private var running: CancellationSignal? = null

    override val available: Boolean
        get() = context.getSystemService(KeyguardManager::class.java).isDeviceSecure

    override fun ask(title: String, done: (CheckResult) -> Unit) {
        running?.cancel()
        val cancel = CancellationSignal()
        running = cancel
        val prompt = BiometricPrompt.Builder(context)
            .setTitle(title)
            .setAllowedAuthenticators(Authenticators.BIOMETRIC_WEAK or Authenticators.DEVICE_CREDENTIAL)
            .build()
        prompt.authenticate(
            cancel,
            context.mainExecutor,
            object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult?) =
                    done(CheckResult.Passed)

                override fun onAuthenticationError(errorCode: Int, errString: CharSequence?) = done(
                    if (errorCode == BiometricPrompt.BIOMETRIC_ERROR_CANCELED) {
                        CheckResult.Interrupted
                    } else {
                        CheckResult.Cancelled
                    },
                )
            },
        )
    }
}

@Composable
fun rememberPhoneCheck(): PhoneCheck {
    // The activity, so the box belongs to this window.
    val context = LocalActivity.current ?: LocalContext.current
    return remember(context) { SystemCheck(context) }
}

/** While this is on screen, the recent apps list gets no picture of the window. */
@Composable
fun KeepOutOfRecents() {
    val activity = LocalActivity.current ?: return
    DisposableEffect(activity) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            activity.setRecentsScreenshotEnabled(false)
        } else {
            // Android 12 has only this, which also stops screenshots of the tab.
            activity.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
        onDispose {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                activity.setRecentsScreenshotEnabled(true)
            } else {
                activity.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
            }
        }
    }
}
