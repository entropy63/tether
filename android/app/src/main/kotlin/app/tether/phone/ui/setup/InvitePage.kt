package app.tether.phone.ui.setup

import android.view.WindowManager
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.keepScreenOn
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.tether.phone.link.InviteFeed
import app.tether.phone.link.InviteStop
import app.tether.phone.link.InviteUi
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Label
import app.tether.phone.ui.ThisDevice
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.common.BitMatrix
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import kotlin.math.floor
import kotlinx.coroutines.delay

/** The white edge that a reader needs around a code, in its squares. */
private const val QUIET = 4

/** A question that has just come up is not answered by a tap meant for what was there before. */
private const val SETTLE_MS = 600L

/** The code as squares, without its edge. */
fun qrSquares(text: String): BitMatrix = QRCodeWriter().encode(
    text, BarcodeFormat.QR_CODE, 0, 0,
    mapOf(EncodeHintType.MARGIN to 0, EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.M),
)

/** Black on white whatever the theme, in whole pixels, so that no edge is soft. */
fun DrawScope.drawQr(code: BitMatrix) {
    drawRect(Color.White)
    val square = floor(size.minDimension / (code.width + 2 * QUIET)).coerceAtLeast(1f)
    val left = floor((size.width - square * code.width) / 2)
    val top = floor((size.height - square * code.height) / 2)
    for (y in 0 until code.height) {
        var x = 0
        while (x < code.width) {
            val from = x
            while (x < code.width && code[x, y]) x++
            if (x > from) {
                drawRect(
                    Color.Black, Offset(left + from * square, top + y * square), Size((x - from) * square, square),
                )
            }
            x++
        }
    }
}

/** Nothing of this window reaches a screenshot, a recording or the recent apps list. */
@Composable
private fun KeepSecret() {
    val window = LocalActivity.current?.window ?: return
    DisposableEffect(window) {
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        onDispose { window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE) }
    }
}

/**
 * This phone shows the code, and answers for the device that scans it. The code lives as long as
 * this page is on the screen. [again] asks for a new one.
 */
@Composable
fun InvitePage(feed: InviteFeed, clock: () -> Long, again: () -> Unit, close: () -> Unit) {
    KeepSecret()
    DisposableEffect(feed) {
        feed.start()
        onDispose { feed.stop() }
    }
    // The page stays, without its code, for whoever comes back.
    LifecycleStartEffect(feed) { onStopOrDispose { feed.stop() } }
    val ui by feed.ui.collectAsStateWithLifecycle()
    InviteScreen(ui, clock, feed::answer, again, close)
}

@Composable
fun InviteScreen(
    ui: InviteUi,
    clock: () -> Long,
    answer: (Long, Boolean) -> Unit,
    again: () -> Unit,
    close: () -> Unit,
) {
    val going = ui is InviteUi.Asking || ui is InviteUi.Code || ui is InviteUi.Question
    BoxWithConstraints(if (going) Modifier.fillMaxSize().keepScreenOn() else Modifier.fillMaxSize()) {
        val beside = maxWidth > maxHeight && maxHeight < 560.dp
        val side = if (beside) maxHeight - 36.dp else minOf(maxWidth - 36.dp, 460.dp)
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).heightIn(min = maxHeight).padding(18.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            when (ui) {
                InviteUi.Asking -> CodePart(null, null, side, beside, close)
                is InviteUi.Code -> CodePart(ui.code, secondsLeft(ui.until, clock), side, beside, close)
                is InviteUi.Question -> Question(ui, secondsLeft(ui.until, clock), answer)
                is InviteUi.Added -> Words("${ui.name} is added.", "It can use your PC now.") {
                    Wide("Done", ButtonKind.Primary, onClick = close)
                }
                is InviteUi.Over -> Words(if (ui.why == InviteStop.Unsure) "Not sure" else "Not added", stopText(ui.why)) {
                    if (mayRetry(ui.why)) Wide("Show a new code", ButtonKind.Primary, onClick = again)
                    Wide("Close", onClick = close)
                }
            }
        }
    }
}

@Composable
private fun secondsLeft(until: Long, clock: () -> Long): Long {
    var now by remember(until) { mutableLongStateOf(clock()) }
    LaunchedEffect(until) {
        while (now < until) {
            // To the next whole second, not one second on.
            delay((until - now - 1) % 1_000 + 1)
            now = clock()
        }
    }
    return ((until - now + 999) / 1_000).coerceAtLeast(0)
}

@Composable
private fun CodePart(code: String?, left: Long?, side: Dp, beside: Boolean, cancel: () -> Unit) {
    val colors = LocalColors.current
    val picture = @Composable {
        Box(
            Modifier.size(side).clip(RoundedCornerShape(20.dp)).background(Color.White),
            contentAlignment = Alignment.Center,
        ) {
            if (code == null) {
                CircularProgressIndicator(color = Color(0xFF5B4DE0))
            } else {
                val squares = remember(code) { qrSquares(code) }
                Canvas(
                    Modifier.fillMaxSize().testTag("code")
                        .semantics { contentDescription = "The code for the other device" },
                ) { drawQr(squares) }
            }
        }
    }
    val words = @Composable {
        Label("Add a phone or tablet", inter(24f, 750), Modifier.fillMaxWidth(), lines = 3)
        Label(
            "Open Tether on the other device and scan this. Both must be on your home Wi-Fi.",
            inter(15f, 450, 1.45f), Modifier.fillMaxWidth().padding(top = 8.dp), colors.muted,
        )
        Label(
            left?.let { "Works for ${timeText(it)}" } ?: "Asking the PC",
            inter(15f, 650), Modifier.fillMaxWidth().padding(top = 12.dp).testTag("left"),
        )
        Wide("Cancel", onClick = cancel)
    }
    if (beside) {
        Row(horizontalArrangement = Arrangement.spacedBy(22.dp), verticalAlignment = Alignment.CenterVertically) {
            picture()
            Column(Modifier.weight(1f)) { words() }
        }
    } else {
        picture()
        Column(Modifier.widthIn(max = 460.dp).padding(top = 18.dp)) { words() }
    }
}

@Composable
private fun Question(ui: InviteUi.Question, left: Long, answer: (Long, Boolean) -> Unit) {
    var settled by remember(ui.id) { mutableStateOf(false) }
    LaunchedEffect(ui.id) {
        delay(SETTLE_MS)
        settled = true
    }
    val text = listOfNotNull(
        "Allow it only if it is yours.",
        ui.becomes?.let { "You already have a device called ${ui.name}. This one becomes $it." },
    ).joinToString("\n\n")
    Words("Allow ${ui.name}?", text) {
        Label(
            if (ui.answered) "Telling the PC" else "Answer within ${timeText(left)}",
            inter(14f, 550), Modifier.fillMaxWidth().padding(top = 14.dp), LocalColors.current.muted,
        )
        val open = settled && !ui.answered
        Wide("Allow", ButtonKind.Primary, open) { answer(ui.id, true) }
        Wide("Don't allow", enabled = open) { answer(ui.id, false) }
    }
}

@Composable
private fun Words(title: String, text: String, below: @Composable () -> Unit) {
    Column(Modifier.widthIn(max = 460.dp)) {
        Label(title, inter(24f, 750), Modifier.fillMaxWidth(), lines = 4)
        Label(text, inter(15f, 450, 1.45f), Modifier.fillMaxWidth().padding(top = 8.dp), LocalColors.current.muted)
        below()
    }
}

@Composable
private fun Wide(
    text: String,
    kind: ButtonKind = ButtonKind.Secondary,
    enabled: Boolean = true,
    onClick: () -> Unit,
) = Button(
    onClick, Modifier.fillMaxWidth().padding(top = 12.dp).heightIn(min = 52.dp),
    kind = kind, enabled = enabled, radius = 14.dp,
) { Label(text, inter(15f, 700), align = TextAlign.Center) }

internal fun timeText(secs: Long): String = "%d:%02d".format(secs / 60, secs % 60)

/** Whether asking again at once can go another way. */
internal fun mayRetry(why: InviteStop): Boolean = when (why) {
    InviteStop.Full, InviteStop.Away, InviteStop.TooOften, InviteStop.Unavailable, InviteStop.NotPaired,
    InviteStop.Unsure -> false
    else -> true
}

internal fun stopText(why: InviteStop): String = when (why) {
    InviteStop.Busy -> "The PC is showing a code or a question already, or another phone is. Finish that first."
    InviteStop.Full -> "This PC can keep 8 devices. Remove one on the PC first, in Settings, Phones."
    InviteStop.Away -> "This works only while this ${ThisDevice.word} is on your home Wi-Fi."
    InviteStop.TooOften -> "This ${ThisDevice.word} has shown many codes. Wait ten minutes, or use the PC to add the device."
    InviteStop.Unavailable -> "The PC is not on a home network now."
    InviteStop.Expired -> "The time is up. No device scanned the code."
    InviteStop.Declined -> "You did not allow it."
    InviteStop.NoAnswer -> "The time to answer is up, so it was not allowed."
    InviteStop.Left -> "The other device stopped waiting."
    InviteStop.Replaced -> "The PC or this ${ThisDevice.word} shows a newer code, so this one ended."
    InviteStop.Failed -> "The PC could not add it."
    InviteStop.Unreachable -> "Cannot reach the PC."
    InviteStop.Lost -> "The connection to the PC was lost, so the code ended."
    InviteStop.Unsure -> "The connection to the PC was lost after you pressed Allow. " +
        "The Phones page on the PC shows whether the device was added."
    InviteStop.Closed -> "The code ended because you left this page."
    InviteStop.NotPaired -> "This ${ThisDevice.word} is not paired with the PC any more."
}
