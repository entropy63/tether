package app.tether.phone.widget

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.util.SizeF
import android.view.View
import android.widget.RemoteViews
import app.tether.phone.EXTRA_PC
import app.tether.phone.MainActivity
import app.tether.phone.Pc
import app.tether.phone.R
import app.tether.phone.TetherApp
import app.tether.phone.link.Phase
import app.tether.phone.pcOf
import app.tether.phone.ui.theme.TetherColors
import androidx.compose.ui.graphics.toArgb

/** The widgets for one action (1×1) and two (2×1). Each one holds its own choice. */
enum class SmallKind(val holds: Int, val provider: Class<out SmallWidget>, val default: List<WidgetButton>) {
    One(1, OneWidget::class.java, listOf(WidgetButton.Wake)),
    Two(2, TwoWidget::class.java, listOf(WidgetButton.Wake, WidgetButton.Sleep)),
}

/** Not exported: only Android's widget service draws through them. */
abstract class SmallWidget(private val kind: SmallKind) : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        val app = context.applicationContext as TetherApp
        keepSyncing(app)
        ids.forEach {
            bindWidget(app, it)
            SmallWidgets.draw(app, it, kind)
        }
    }

    override fun onDeleted(context: Context, ids: IntArray) {
        ids.forEach((context.applicationContext as TetherApp).settings::forgetWidget)
    }
}

class OneWidget : SmallWidget(SmallKind.One)

class TwoWidget : SmallWidget(SmallKind.Two)

/** A small widget on the home screen and what it holds. */
data class PlacedSmall(val id: Int, val kind: SmallKind, val buttons: List<WidgetButton>)

/** What fits under an icon. */
fun shortLabel(button: WidgetButton, on: Boolean): String = when (button) {
    WidgetButton.PlayPause -> "Play"
    WidgetButton.PhoneSound -> if (on) "Paused" else "Audio"
    WidgetButton.Black -> if (on) "Show" else "Black"
    else -> button.label
}

/** Why the PC cannot be told anything now, in a word or two; `null` while it can. */
fun shortStatus(phase: Phase?): String? = when (phase) {
    Phase.Off -> "Can't reach"
    Phase.Waking -> "Waking"
    Phase.NoNetwork -> "No network"
    Phase.NoAway -> "Not home"
    Phase.Forgotten -> "Pair again"
    Phase.NoPermission, Phase.WrongPc, Phase.Mismatch -> "Open app"
    Phase.Online, Phase.Connecting, Phase.NotPaired, null -> null
}

/** How much room the home screen gave. */
enum class SmallRoom(val size: (SmallKind) -> SizeF) {
    Icons({ SizeF(40f * it.holds, 40f) }),
    Labels({ SizeF(48f * it.holds, 70f) }),
    Status({ SizeF(48f * it.holds, 92f) }),
}

private val slots = intArrayOf(R.id.button0, R.id.button1)
private val circles = intArrayOf(R.id.circle0, R.id.circle1)
private val icons = intArrayOf(R.id.icon0, R.id.icon1)
private val labels = intArrayOf(R.id.label0, R.id.label1)

fun smallViews(context: Context, model: WidgetModel, kind: SmallKind, id: Int, room: SmallRoom): RemoteViews {
    val views = RemoteViews(context.packageName, if (kind == SmallKind.One) R.layout.widget_one else R.layout.widget_two)
    val (day, night) = widgetColors(model.theme)
    fun colour(view: Int, method: String, pick: (TetherColors) -> androidx.compose.ui.graphics.Color) =
        views.setColorInt(view, method, pick(day).toArgb(), pick(night).toArgb())

    colour(R.id.panel, "setColorFilter") { it.window }
    colour(R.id.dot, "setColorFilter") { if (model.phase == Phase.Online) it.ok else it.muted }
    val open = PendingIntent.getActivity(
        context, 0, Intent(context, MainActivity::class.java),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
    views.setOnClickPendingIntent(android.R.id.background, open)

    val seen = model.state.takeIf { model.phase == Phase.Online }
    val asleep = model.phase == Phase.Off || model.phase == Phase.Waking
    val trouble = if (model.paired) shortStatus(model.phase) else "Pair"
    if (kind == SmallKind.Two) {
        val line = model.note ?: trouble ?: model.pcName
        views.setTextViewText(R.id.status, line)
        colour(R.id.status, "setTextColor") { it.muted }
        views.setViewVisibility(R.id.header, if (room == SmallRoom.Status) View.VISIBLE else View.GONE)
    }
    slots.take(kind.holds).indices.forEach { i ->
        val button = model.buttons.getOrNull(i)
        views.setViewVisibility(slots[i], if (button == null) View.GONE else View.VISIBLE)
        if (button == null) return@forEach
        val on = WidgetButtons.isOn(button, seen)
        val wakes = button == WidgetButton.Wake && asleep
        // Drawn faint where a press would not get through, and Wake while the PC is on.
        val quiet = !wakes && (button == WidgetButton.Wake || trouble != null)
        val filled = model.paired && (wakes || on)
        val name = shortLabel(button, on)
        val text = when {
            // The only line a 1×1 has: what the tap came to, or why it cannot work.
            kind == SmallKind.One -> model.note ?: trouble?.takeUnless { wakes } ?: name
            // Without the line above, the labels carry it.
            room != SmallRoom.Status && i == 0 && model.note != null -> model.note
            else -> name
        }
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
        views.setTextViewText(labels[i], text)
        colour(labels[i], "setTextColor") { it.text }
        views.setViewVisibility(labels[i], if (room == SmallRoom.Icons) View.GONE else View.VISIBLE)
        val said = listOfNotNull(button.label, "on".takeIf { on }, model.note ?: trouble).joinToString(", ")
        val press = if (model.paired) tap(context, button, id, model.pc) else open
        views.setContentDescription(slots[i], said)
        views.setOnClickPendingIntent(slots[i], press)
        // All of a 1×1 is its button.
        if (kind == SmallKind.One) {
            views.setContentDescription(android.R.id.background, said)
            views.setOnClickPendingIntent(android.R.id.background, press)
        }
    }
    return views
}

object SmallWidgets {
    private fun manager(context: Context) = context.getSystemService(AppWidgetManager::class.java)

    private fun component(context: Context, kind: SmallKind) = ComponentName(context, kind.provider)

    /** Which of the two [id] is; `null` if it is none of Tether's small widgets. */
    fun kindOf(context: Context, id: Int): SmallKind? = SmallKind.entries.firstOrNull { id in ids(context, it) }

    private fun ids(context: Context, kind: SmallKind): IntArray =
        runCatching { manager(context)?.getAppWidgetIds(component(context, kind)) }.getOrNull() ?: IntArray(0)

    fun placed(app: TetherApp): List<PlacedSmall> =
        SmallKind.entries.flatMap { kind -> ids(app, kind).map { PlacedSmall(it, kind, buttons(app, it, kind)) } }

    fun buttons(app: TetherApp, id: Int, kind: SmallKind): List<WidgetButton> =
        app.settings.prefs.value.smallWidgets[id]?.take(kind.holds) ?: kind.default

    fun draw(app: TetherApp, id: Int, kind: SmallKind, note: String? = null): Unit = synchronized(TetherWidget.drawing) {
        val manager = manager(app) ?: return
        val model = TetherWidget.model(app, widgetPc(app, id)).copy(buttons = buttons(app, id, kind), note = note)
        // The home screen picks the largest of these that fits.
        val sizes = SmallRoom.entries.associate { it.size(kind) to smallViews(app, model, kind, id, it) }
        manager.updateAppWidget(id, RemoteViews(sizes))
    }

    /** Redraw one, with what a tap on it came to. */
    fun update(app: TetherApp, id: Int, note: String? = null) {
        draw(app, id, kindOf(app, id) ?: return, note)
    }

    fun updateAll(app: TetherApp) = placed(app).forEach { draw(app, it.id, it.kind) }

    /** A choice made for a widget, which is for [pc] if it is a new one. */
    fun choose(app: TetherApp, id: Int, buttons: List<WidgetButton>, pc: Pc? = app.pcs.current.value) {
        val kind = kindOf(app, id) ?: return
        bindWidget(app, id, pc)
        app.settings.setSmallWidget(id, buttons.take(kind.holds))
        draw(app, id, kind)
    }

    /**
     * Asks the home screen to take a new one holding [buttons], which brings up Android's
     * own box. `false` if it cannot or would not.
     */
    fun request(context: Context, kind: SmallKind, buttons: List<WidgetButton>): Boolean = runCatching {
        val manager = manager(context)
        val pc = (context.applicationContext as TetherApp).pcs.current.value?.id
        // Android adds the new widget's id, so this one may be written into. It names
        // its receiver, which is not exported.
        val done = PendingIntent.getBroadcast(
            context, kind.ordinal,
            Intent(context, PinnedReceiver::class.java)
                .setData(Uri.parse("tether-pin://${kind.name}/${pc.orEmpty()}"))
                .putExtra(EXTRA_CHOSEN, WidgetButtons.encode(buttons))
                .putExtra(EXTRA_PC, pc),
            PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        manager != null && manager.isRequestPinAppWidgetSupported &&
            manager.requestPinAppWidget(component(context, kind), null, done)
    }.getOrDefault(false)
}

const val EXTRA_CHOSEN = "chosen"

/** A widget asked for inside Tether has arrived: give it what was picked. Not exported. */
class PinnedReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val id = intent.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
        val chosen = intent.getStringExtra(EXTRA_CHOSEN) ?: return
        val app = context.applicationContext as TetherApp
        SmallWidgets.choose(app, id, WidgetButtons.read(chosen), app.pcs.find(pcOf(intent)))
    }
}
