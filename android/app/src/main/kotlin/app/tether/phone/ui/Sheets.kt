package app.tether.phone.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/**
 * For what another app brings up: a tap does not count while something is drawn on top of the sheet, so that
 * nobody is led to press through it. The sheet has a window of its own, which the activity's does not speak for.
 */
val LocalSheetGuarded = staticCompositionLocalOf { false }

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Sheet(onDismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val colors = LocalColors.current
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp),
        containerColor = colors.window,
        contentColor = colors.text,
        tonalElevation = 0.dp,
        scrimColor = Color(0xAA000000),
        dragHandle = null,
        contentWindowInsets = { WindowInsets(0) },
    ) {
        if (LocalSheetGuarded.current) {
            val window = LocalView.current.rootView
            SideEffect { window.filterTouchesWhenObscured = true }
        }
        Column(
            Modifier
                .fillMaxWidth()
                .topEdge(colors.line)
                .verticalScroll(rememberScrollState())
                .navigationBarsPadding()
                .padding(start = 22.dp, end = 22.dp, top = 26.dp, bottom = 28.dp),
            content = content,
        )
    }
}

/** A hairline along the top of the sheet, following its rounded corners. */
private fun Modifier.topEdge(color: Color) = drawBehind {
    val line = 1.dp.toPx()
    val corner = 28.dp.toPx() - line / 2
    val box = Size(corner * 2, corner * 2)
    val top = line / 2
    drawArc(color, 180f, 90f, false, Offset(top, top), box, style = Stroke(line))
    drawLine(color, Offset(top + corner, top), Offset(size.width - top - corner, top), line)
    drawArc(color, 270f, 90f, false, Offset(size.width - top - corner * 2, top), box, style = Stroke(line))
}

/** "Are you sure": the question, what is lost, Cancel and the solid danger button. */
@Composable
fun ConfirmSheet(
    icon: Int,
    question: String,
    loss: String,
    action: String,
    onCancel: () -> Unit,
    onConfirm: () -> Unit,
    /** Something is lost by saying yes: red icon and button. */
    danger: Boolean = true,
) {
    Sheet(onDismiss = onCancel) { ConfirmContent(icon, question, loss, action, onCancel, onConfirm, danger) }
}

/** The inside of [ConfirmSheet], also used by the widget's dialog. */
@Composable
fun ConfirmContent(
    icon: Int,
    question: String,
    loss: String,
    action: String,
    onCancel: () -> Unit,
    onConfirm: () -> Unit,
    danger: Boolean = true,
    /** Where [action] is itself a "Cancel", something else. */
    cancel: String = "Cancel",
) {
    val colors = LocalColors.current
    Box(
        Modifier.size(54.dp).clip(CircleShape).background(if (danger) colors.dangerFill else colors.selected),
        contentAlignment = Alignment.Center,
    ) { Glyph(icon, 28.dp, if (danger) colors.danger else colors.onSelected) }
    Label(question, inter(20f, 700), Modifier.padding(top = 14.dp))
    Label(loss, inter(14f, 450, 1.4f), Modifier.padding(top = 6.dp, bottom = 20.dp), colors.muted)
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Button(onCancel, Modifier.weight(1f).heightIn(min = 48.dp), radius = 14.dp) {
            Label(cancel, inter(15f, 700), align = TextAlign.Center)
        }
        Button(
            onConfirm,
            Modifier.weight(1f).heightIn(min = 48.dp).testTag("confirm"),
            kind = if (danger) ButtonKind.DangerSolid else ButtonKind.Primary,
            radius = 14.dp,
        ) {
            Label(action, inter(15f, 700), align = TextAlign.Center)
        }
    }
}
