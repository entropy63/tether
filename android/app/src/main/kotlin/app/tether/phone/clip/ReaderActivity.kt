package app.tether.phone.clip

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.WindowManager
import app.tether.phone.R
import app.tether.phone.TetherApp

/**
 * A window with nothing in it. Android lets an app read the clipboard only while it
 * has the focus: this takes it for a moment, reads, and is gone again.
 */
class ReaderActivity : Activity() {
    private val handler = Handler(Looper.getMainLooper())
    private val engine get() = (application as TetherApp).clipboard as? ClipboardEngine
    private var tries = 0
    private var reading = false
    private var focused = false
    private val again = Runnable(::read)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Touches go to the app underneath.
        window.addFlags(
            WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL,
        )
        // Never left lying over another app, whatever happens.
        handler.postDelayed(::finish, GIVE_UP_MS)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) focused = true
        if (hasFocus && !intent.getBooleanExtra(EXPLICIT, false)) engine?.windowOpened()
        if (hasFocus && !reading) read()
    }

    private fun read() {
        handler.removeCallbacks(again)
        val engine = engine ?: return finish()
        if (isFinishing || reading) return
        val explicit = intent.getBooleanExtra(EXPLICIT, false)
        // The person pressed "Send clipboard": the service may as well run.
        if (explicit) engine.ensureService()
        when (engine.readClipboard(explicit, byWindow = !explicit, release = ::finish)) {
            Read.Taken -> reading = true
            // Right after a copy the clip is sometimes not there to read yet.
            Read.Unreadable -> if (tries < RETRIES_MS.size) {
                handler.postDelayed(again, RETRIES_MS[tries++])
            } else {
                if (explicit) engine.say(R.string.clip_nothing)
                finish()
            }
            Read.Nothing -> {
                if (explicit) engine.say(R.string.clip_nothing)
                finish()
            }
        }
    }

    override fun onDestroy() {
        handler.removeCallbacksAndMessages(null)
        if (!focused && !intent.getBooleanExtra(EXPLICIT, false)) engine?.windowMissed()
        super.onDestroy()
    }

    companion object {
        private const val EXPLICIT = "explicit"
        private const val GIVE_UP_MS = 5_000L
        private val RETRIES_MS = longArrayOf(150, 400)

        fun intent(context: Context, explicit: Boolean): Intent = Intent(context, ReaderActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_ANIMATION)
            .putExtra(EXPLICIT, explicit)
    }
}
