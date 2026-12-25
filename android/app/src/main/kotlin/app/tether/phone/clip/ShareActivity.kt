package app.tether.phone.clip

import android.app.Activity
import android.os.Bundle
import app.tether.phone.R
import app.tether.phone.TetherApp

/**
 * "Share" to Tether. It shows nothing but a short message, and stays just long enough
 * to open what was shared: the permission to read it ends with this window.
 */
class ShareActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val engine = (application as TetherApp).clipboard as? ClipboardEngine
        // Recreated or without anything to keep: nothing to do a second time.
        if (engine == null || savedInstanceState != null) return finish()
        engine.ensureService()
        if (!engine.share(intent, release = ::finish)) {
            engine.say(R.string.clip_unreadable)
            finish()
        }
    }
}
