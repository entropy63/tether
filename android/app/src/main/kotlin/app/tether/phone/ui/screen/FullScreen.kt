package app.tether.phone.ui.screen

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.ActivityInfo
import android.view.ViewGroup
import android.view.WindowManager
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import app.tether.phone.R
import app.tether.phone.input.InputEvent
import app.tether.phone.input.TouchPhase
import app.tether.phone.input.Touchpad
import app.tether.phone.screen.PcScreen
import app.tether.phone.ui.Choice
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.keys.TouchFeel
import app.tether.phone.ui.keys.TypingField
import app.tether.phone.ui.keys.fingers
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** What the buttons of the full screen do. */
class FullActions(
    val send: (List<InputEvent>) -> Unit = {},
    /** Try the picture again. */
    val start: () -> Unit = {},
    val touchMode: (Boolean) -> Unit = {},
    val settings: () -> Unit = {},
    val nextScreen: () -> Unit = {},
    val exit: () -> Unit = {},
    val feel: TouchFeel = TouchFeel(),
    /** The fingers left the touchpad. */
    val lifted: () -> Unit = {},
)

/** The PC's screen over the whole phone, without the system's bars. */
@Composable
fun FullScreen(ui: PaneUi, touch: Boolean, onSurface: OnSurface, actions: FullActions) {
    Dialog(actions.exit, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        Immersive()
        FullScreenContent(ui, touch, onSurface, actions)
    }
}

/**
 * The picture with the two buttons at its side. With [touch] a finger on the
 * picture is a finger on the PC; without, the whole screen is a touchpad.
 */
@Composable
fun FullScreenContent(
    ui: PaneUi,
    touch: Boolean,
    onSurface: OnSurface,
    actions: FullActions,
    menuAtFirst: Boolean = false,
) {
    val context = LocalContext.current
    val colors = LocalColors.current
    var menu by remember { mutableStateOf(menuAtFirst) }
    val current by rememberUpdatedState(actions)
    val field = remember { TypingField(context) }
    field.onTyped = { current.send(it) }
    DisposableEffect(field) { onDispose { field.hide() } }

    val scope = rememberCoroutineScope()
    val touchpad = remember {
        Touchpad(
            out = { current.send(listOf(it)) },
            later = { millis, run ->
                val job = scope.launch {
                    delay(millis)
                    run()
                }
                ({ job.cancel() })
            },
            sensitivity = { current.feel.sensitivity },
            zoom = { current.feel.zoom },
            middle = { current.feel.middle },
        )
    }
    val info = ui.screen.info
    val shown = info?.screens?.firstOrNull { it.id == info.screen }
    val shape = if (info == null) 16f / 9f else info.width.toFloat() / info.height

    Box(Modifier.fillMaxSize().background(Color.Black).imePadding()) {
        val pad = if (touch) Modifier else Modifier.pointerInput(touchpad) { fingers(touchpad) { current.lifted() } }
        BoxWithConstraints(Modifier.fillMaxSize().testTag("full").then(pad), Alignment.Center) {
            val width = minOf(maxWidth, maxHeight * shape)
            val onPicture = if (touch && shown != null && shown.width > 0 && shown.height > 0) {
                Modifier.pointerInput(shown) { touches(shown) { current.send(listOf(it)) } }
            } else {
                Modifier
            }
            Box(Modifier.width(width).height(width / shape).testTag("full picture").then(onPicture)) {
                Picture(onSurface)
                Pointer(ui.screen.pointer)
            }
        }
        words(ui.screen.phase)?.let { (message, again) ->
            Box(
                Modifier
                    .align(Alignment.Center)
                    .widthIn(max = 420.dp)
                    .clip(RoundedCornerShape(14.dp))
                    .background(SHADE)
                    .then(if (again) Modifier.clickable(role = Role.Button, onClick = actions.start) else Modifier)
                    .padding(18.dp),
            ) {
                TextUpTo { Label(message, inter(14f, 550, 1.4f), color = Color.White, align = TextAlign.Center) }
            }
        }
        // A touch beside the menu only closes it.
        if (menu) Box(Modifier.fillMaxSize().pointerInput(Unit) { awaitDown { menu = false } })
        Row(Modifier.align(Alignment.TopEnd).padding(10.dp), Arrangement.spacedBy(10.dp)) {
            if (menu) Menu(ui, touch, shown, actions) { menu = false }
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                SideButton(R.drawable.ic_more, "Options", menu) { menu = !menu }
                SideButton(R.drawable.ic_keyboard, "Keyboard", false) {
                    menu = false
                    if (field.hasFocus()) {
                        field.hide()
                        field.clearFocus()
                    } else {
                        field.show()
                    }
                }
            }
        }
        // There, but not seen: the keyboard writes into it.
        AndroidView({ field }, Modifier.size(1.dp).graphicsLayer { alpha = 0f })
    }
}

@Composable
private fun SideButton(icon: Int, description: String, chosen: Boolean, onClick: () -> Unit) {
    val colors = LocalColors.current
    Box(
        Modifier
            .size(48.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(if (chosen) colors.accent else SHADE)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description },
        Alignment.Center,
    ) { Glyph(icon, 22.dp, if (chosen) colors.onAccent else Color.White) }
}

@Composable
private fun Menu(ui: PaneUi, touch: Boolean, shown: PcScreen?, actions: FullActions, close: () -> Unit) {
    val colors = LocalColors.current
    TextUpTo {
        Column(
            Modifier
                .width(300.dp)
                .clip(RoundedCornerShape(18.dp))
                .background(colors.window)
                // Nothing under it is touched through it.
                .pointerInput(Unit) {}
                .verticalScroll(rememberScrollState())
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Label("Touch works as", inter(12.5f, 650), color = colors.muted)
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp)) {
                Choice(!touch, { actions.touchMode(false) }, Modifier.weight(1f)) {
                    Label("Touchpad", inter(13f, 700), lines = 1)
                }
                Choice(touch, { actions.touchMode(true) }, Modifier.weight(1f)) {
                    Label("Touch", inter(13f, 700), lines = 1)
                }
            }
            Label(
                if (touch) "Touch the picture as on a touch screen. Hold for right click."
                else "Slide to move the pointer. Tap to click.",
                inter(12f, 450, 1.4f), color = colors.muted,
            )
            MenuRow(R.drawable.ic_tune, "Preview settings") {
                close()
                actions.settings()
            }
            if ((ui.screen.info?.screens?.size ?: 0) > 1) {
                MenuRow(R.drawable.ic_monitor, "Screen: ${shown?.name.orEmpty()}", actions.nextScreen)
            }
            MenuRow(R.drawable.ic_fullscreen_exit, "Exit full screen", actions.exit)
        }
    }
}

@Composable
private fun MenuRow(icon: Int, label: String, onClick: () -> Unit) {
    val colors = LocalColors.current
    Row(
        Modifier
            .fillMaxWidth()
            .height(44.dp)
            .clip(RoundedCornerShape(12.dp))
            .background(colors.card)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Glyph(icon, 20.dp, colors.text)
        Label(label, inter(13.5f, 700), lines = 1)
    }
}

private suspend fun PointerInputScope.awaitDown(then: () -> Unit) {
    awaitPointerEventScope {
        while (true) {
            val event = awaitPointerEvent()
            event.changes.forEach { it.consume() }
            if (event.changes.none { it.pressed }) then()
        }
    }
}

/** Every finger on the picture is a finger on [screen] of the PC. */
private suspend fun PointerInputScope.touches(screen: PcScreen, send: (InputEvent) -> Unit) {
    /** Each finger that is down, as last sent. */
    val down = HashMap<PointerId, InputEvent.Touch>()
    fun part(at: Float, of: Int, on: Int) = (at / of * on).toInt().coerceIn(0, on - 1)
    fun here(change: PointerInputChange, id: Int, phase: TouchPhase) = InputEvent.Touch(
        id, phase,
        screen.x + part(change.position.x, size.width, screen.width),
        screen.y + part(change.position.y, size.height, screen.height),
    )
    try {
        awaitPointerEventScope {
            while (true) {
                for (change in awaitPointerEvent().changes) {
                    val last = down[change.id]
                    if (last == null) {
                        if (!change.pressed || change.previousPressed) continue
                        // Ten is as many as the PC takes.
                        val id = (0..9).firstOrNull { n -> down.values.none { it.id == n } } ?: continue
                        down[change.id] = here(change, id, TouchPhase.Down).also(send)
                    } else {
                        val now = here(change, last.id, TouchPhase.Move)
                        if (now.x != last.x || now.y != last.y) {
                            send(now)
                            down[change.id] = now
                        }
                        if (!change.pressed) {
                            send(now.copy(phase = TouchPhase.Up))
                            down.remove(change.id)
                        }
                    }
                    change.consume()
                }
            }
        }
    } finally {
        down.values.forEach { send(it.copy(phase = TouchPhase.Up)) }
    }
}

/** The status and navigation bars are away until swiped for. */
@Composable
private fun Immersive() {
    val view = LocalView.current
    DisposableEffect(view) {
        (view.parent as? DialogWindowProvider)?.window?.let { window ->
            window.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
            window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
            window.attributes = window.attributes.apply {
                layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
            }
            WindowCompat.getInsetsController(window, view).apply {
                systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                hide(WindowInsetsCompat.Type.systemBars())
            }
        }
        onDispose {}
    }
}

private fun Context.activity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.activity()
    else -> null
}

/** The phone is held sideways while this is shown. */
@Composable
internal fun LyingDown() {
    val context = LocalContext.current
    DisposableEffect(context) {
        val activity = context.activity()
        val before = activity?.requestedOrientation ?: ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        activity?.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        onDispose { activity?.requestedOrientation = before }
    }
}
