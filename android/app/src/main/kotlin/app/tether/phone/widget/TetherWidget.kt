package app.tether.phone.widget

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.view.View
import android.widget.RemoteViews
import app.tether.phone.MainActivity
import app.tether.phone.R
import app.tether.phone.TetherApp
import app.tether.phone.clip.ClipboardEngine
import app.tether.phone.data.ThemeChoice
import app.tether.phone.link.Answers
import app.tether.phone.link.PcState
import app.tether.phone.link.Phase
import app.tether.phone.ui.theme.BlackColors
import app.tether.phone.ui.theme.DarkColors
import app.tether.phone.ui.theme.TetherColors
import app.tether.phone.ui.theme.colors
import androidx.compose.ui.graphics.toArgb

/** Everything the widget draws. It only ever shows what was last seen. */
data class WidgetModel(
    val paired: Boolean,
    val pcName: String,
    val phase: Phase?,
    val state: PcState?,
    val buttons: List<WidgetButton>,
    val theme: ThemeChoice,
    /** What the last tap came to, shown in place of the PC's status until that changes. */
    val note: String? = null,
)

fun widgetStatus(phase: Phase?): String = when (phase) {
    Phase.Online -> "On"
    Phase.Off -> "Can't reach PC"
    Phase.NoNetwork -> "No network"
    Phase.NoAway -> "Not at home"
    Phase.NoPermission -> "Open Tether"
    Phase.Waking -> "Wake sent"
    Phase.Forgotten -> "Pair again"
    Phase.WrongPc, Phase.Mismatch -> "Open Tether"
    Phase.NotPaired, Phase.Connecting, null -> ""
}

private val circles = intArrayOf(R.id.circle0, R.id.circle1, R.id.circle2, R.id.circle3, R.id.circle4)
private val icons = intArrayOf(R.id.icon0, R.id.icon1, R.id.icon2, R.id.icon3, R.id.icon4)
private val labels = intArrayOf(R.id.label0, R.id.label1, R.id.label2, R.id.label3, R.id.label4)
private val slots = intArrayOf(R.id.button0, R.id.button1, R.id.button2, R.id.button3, R.id.button4)

/** What a widget wears by day and by night. It has no Black: there it stays as with Dark. */
internal fun widgetColors(theme: ThemeChoice): Pair<TetherColors, TetherColors> =
    theme.colors(night = false).forWidget() to theme.colors(night = true).forWidget()

private fun TetherColors.forWidget() = if (this == BlackColors) DarkColors else this

fun widgetViews(context: Context, model: WidgetModel): RemoteViews {
    val views = RemoteViews(context.packageName, R.layout.widget)
    // The launcher draws the widget, so the app's own theme choice is put into the colours.
    val (day, night) = widgetColors(model.theme)
    fun colour(view: Int, method: String, pick: (TetherColors) -> androidx.compose.ui.graphics.Color) =
        views.setColorInt(view, method, pick(day).toArgb(), pick(night).toArgb())

    colour(R.id.panel, "setColorFilter") { it.window }
    colour(R.id.pc_name, "setTextColor") { it.text }
    colour(R.id.status, "setTextColor") { it.muted }
    colour(R.id.dot, "setColorFilter") { if (model.phase == Phase.Online) it.ok else it.muted }

    views.setTextViewText(R.id.pc_name, if (model.paired) model.pcName else context.getString(R.string.app_name))
    views.setTextViewText(
        R.id.status,
        model.note
            ?: if (model.paired) widgetStatus(model.phase) else context.getString(R.string.widget_not_paired),
    )
    val open = PendingIntent.getActivity(
        context, 0, Intent(context, MainActivity::class.java),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
    views.setOnClickPendingIntent(R.id.header, open)
    views.setOnClickPendingIntent(android.R.id.background, open)

    // While the PC is out of reach, Wake is the one to press.
    // A switch is only drawn as on while the PC was last seen on.
    val seen = model.state.takeIf { model.phase == Phase.Online }
    val asleep = model.phase == Phase.Off || model.phase == Phase.Waking
    slots.indices.forEach { i ->
        val button = model.buttons.getOrNull(i).takeIf { model.paired }
        views.setViewVisibility(slots[i], if (button == null) View.GONE else View.VISIBLE)
        if (button == null) return@forEach
        val quiet = button == WidgetButton.Wake && !asleep
        val filled = (button == WidgetButton.Wake && asleep) || WidgetButtons.isOn(button, seen)
        val label = WidgetButtons.label(button, seen)
        views.setImageViewResource(circles[i], if (quiet) R.drawable.widget_circle_dashed else R.drawable.widget_circle)
        colour(circles[i], "setColorFilter") { if (quiet) it.line else if (filled) it.accent else it.raise }
        views.setImageViewResource(icons[i], WidgetButtons.icon(button, seen))
        colour(icons[i], "setColorFilter") {
            when {
                filled -> it.onAccent
                quiet -> it.muted
                button == WidgetButton.ShutDown -> it.danger
                else -> it.text
            }
        }
        views.setTextViewText(labels[i], label)
        colour(labels[i], "setTextColor") { it.text }
        val on = when {
            !WidgetButtons.isOn(button, seen) -> ""
            button == WidgetButton.Black -> ", the screens are black"
            else -> ", on"
        }
        views.setContentDescription(slots[i], label + on)
        views.setOnClickPendingIntent(slots[i], tap(context, button))
    }
    return views
}

/**
 * Explicit and immutable. Restart and Shut down open the question first. [widget] is the
 * small widget that was pressed, so that the outcome is written on that one.
 */
internal fun tap(context: Context, button: WidgetButton, widget: Int? = null): PendingIntent {
    val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
    val action = "app.tether.phone.widget.${button.name}"
    return if (WidgetButtons.needsConfirm(button)) {
        val intent = Intent(context, ConfirmActivity::class.java)
            .setAction(action)
            .putExtra(EXTRA_BUTTON, button.name)
            // A fresh question each time.
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
            .forWidget(widget)
        PendingIntent.getActivity(context, button.ordinal + 1, intent, flags)
    } else {
        PendingIntent.getBroadcast(context, button.ordinal + 1, actionIntent(context, button, widget), flags)
    }
}

const val EXTRA_BUTTON = "button"

/** The address tells one widget's press from another's. */
private fun Intent.forWidget(widget: Int?): Intent = if (widget == null) {
    this
} else {
    setData(Uri.parse("tether-widget://$widget")).putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, widget)
}

fun widgetOf(intent: Intent): Int? = intent
    .getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
    .takeIf { it != AppWidgetManager.INVALID_APPWIDGET_ID }

fun actionIntent(context: Context, button: WidgetButton, widget: Int? = null): Intent =
    Intent(context, WidgetActionReceiver::class.java)
        .setAction("app.tether.phone.widget.${button.name}")
        .putExtra(EXTRA_BUTTON, button.name)
        // The person is waiting for it.
        .addFlags(Intent.FLAG_RECEIVER_FOREGROUND)
        .forWidget(widget)

/**
 * After an update Android can drop the broadcast that restarts sync, while it still has
 * the widgets redrawn. Does nothing if sync is off or already running, or Tether is stopped.
 */
internal fun keepSyncing(app: TetherApp) {
    if (app.settings.prefs.value.sync) (app.clipboard as? ClipboardEngine)?.ensureService()
}

class TetherWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        keepSyncing(context.applicationContext as TetherApp)
        manager.updateAppWidget(ids, widgetViews(context, model(context.applicationContext as TetherApp)))
    }

    companion object {
        fun model(app: TetherApp): WidgetModel {
            val record = app.store.record()
            val prefs = app.settings.prefs.value
            return WidgetModel(
                paired = record != null,
                pcName = record?.let(Answers::pcName) ?: "PC",
                phase = app.store.status(),
                state = app.store.lastState(),
                buttons = prefs.widgetButtons,
                theme = prefs.theme,
            )
        }

        fun update(app: TetherApp, note: String? = null) {
            // With nothing of its own to say, the news is for the small ones too.
            if (note == null) SmallWidgets.updateAll(app)
            val manager = app.getSystemService(AppWidgetManager::class.java) ?: return
            val ids = manager.getAppWidgetIds(ComponentName(app, TetherWidget::class.java))
            if (ids.isNotEmpty()) manager.updateAppWidget(ids, widgetViews(app, model(app).copy(note = note)))
        }
    }
}
