package app.tether.copyprobe

import android.app.Activity
import android.content.ClipboardManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.provider.Settings
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView

class ResultsActivity : Activity() {
    private lateinit var status: TextView
    private lateinit var list: TextView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val pad = (16 * resources.displayMetrics.density).toInt()
        fun text() = TextView(this).apply {
            textSize = 15f
            setPadding(0, pad / 2, 0, pad / 2)
        }
        fun button(label: Int, onClick: () -> Unit) = Button(this).apply {
            setText(label)
            setOnClickListener { onClick() }
        }
        val column = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }
        column.addView(text().apply { setText(R.string.intro) })
        column.addView(button(R.string.open_settings) { startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)) })
        status = text().also(column::addView)
        column.addView(
            button(R.string.clear) {
                Results(this).clear()
                show()
            },
        )
        list = text().also(column::addView)
        setContentView(ScrollView(this).apply {
            fitsSystemWindows = true
            addView(column)
        })
    }

    // Android hands over the clipboard to the app with the focus, so not before this.
    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) show()
    }

    private fun show() {
        val results = Results(this)
        val on = Settings.Secure.getString(contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES)
            .orEmpty().split(':')
            .any { ComponentName.unflattenFromString(it) == ComponentName(this, CopyNoticer::class.java) }
        val stamp = (getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager)
            .primaryClipDescription?.timestamp
        val last = when (stamp) {
            null -> R.string.nothing_copied
            results.lastStamp -> R.string.last_noticed
            else -> R.string.last_missed
        }
        status.text = "${getString(if (on) R.string.service_on else R.string.service_off)}\n${getString(last)}"
        list.text = results.lines.joinToString("\n\n")
    }
}
