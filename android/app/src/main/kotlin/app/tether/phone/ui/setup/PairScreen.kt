package app.tether.phone.ui.setup

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/**
 * Step two of first run. [preview] is the live camera; without it (not allowed, or in
 * tests) the window shows a faint code.
 */
@Composable
fun PairScreen(
    state: PairState,
    localNetwork: Permission,
    camera: Permission,
    allowLocalNetwork: () -> Unit,
    allowCamera: () -> Unit,
    retry: () -> Unit,
    cancel: () -> Unit,
    modifier: Modifier = Modifier,
    back: (() -> Unit)? = null,
    preview: (@Composable BoxScope.() -> Unit)? = null,
) {
    val colors = LocalColors.current
    Column(
        modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 18.dp, vertical = 26.dp),
    ) {
        Steps(2)
        Label("Pair with your PC", inter(26f, 750), Modifier.padding(top = 18.dp, bottom = 8.dp))
        Label(
            "On the PC, open Settings, then Phones, and show the code. A phone that is already paired can show " +
                "one too, in its Settings. Point the camera at it.",
            inter(15f, 450, 1.45f), color = colors.muted,
        )
        Box(
            Modifier.padding(vertical = 14.dp).size(300.dp).align(Alignment.CenterHorizontally),
            contentAlignment = Alignment.Center,
        ) {
            Box(
                Modifier.fillMaxSize().clip(RoundedCornerShape(28.dp)).background(colors.card),
                contentAlignment = Alignment.Center,
            ) {
                // While waiting for the PC the camera is off.
                if (state is PairState.Waiting) {
                    Column(
                        Modifier.padding(24.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(20.dp),
                    ) {
                        CircularProgressIndicator(color = colors.accent)
                        Label(state.pcName, inter(20f, 700), align = TextAlign.Center, lines = 2)
                    }
                } else if (preview != null && camera == Permission.Allowed) {
                    preview()
                } else {
                    Glyph(R.drawable.ic_qr, 120.dp, colors.line)
                }
            }
            CornerFrame()
        }
        val waiting = state is PairState.Waiting
        val allowed = localNetwork == Permission.Allowed && camera == Permission.Allowed
        val note = when {
            waiting -> "Now press Allow where the code is shown."
            localNetwork != Permission.Allowed -> "Tether needs local network access to reach your PC."
            camera != Permission.Allowed -> "Tether needs the camera to scan the code."
            state is PairState.Failed -> state.message
            else -> "You only do this once. Pair on your home Wi-Fi."
        }
        val failed = state is PairState.Failed && allowed
        Label(
            note, if (waiting) inter(16f, 650, 1.5f) else inter(13f, 450, 1.5f), Modifier.fillMaxWidth(),
            when {
                waiting -> colors.text
                failed && (state as PairState.Failed).problem -> colors.danger
                else -> colors.muted
            },
            align = TextAlign.Center,
        )
        val action: Pair<String, () -> Unit>? = when {
            waiting -> null
            localNetwork != Permission.Allowed -> allowText(localNetwork, "Allow local network") to allowLocalNetwork
            camera != Permission.Allowed -> allowText(camera, "Allow camera") to allowCamera
            failed -> "Try again" to retry
            else -> null
        }
        action?.let { (text, onClick) ->
            Button(
                onClick, Modifier.fillMaxWidth().padding(top = 16.dp).height(56.dp),
                kind = ButtonKind.Primary, radius = 16.dp,
            ) { Label(text, inter(15f, 800)) }
        }
        if (waiting) {
            Button(cancel, Modifier.fillMaxWidth().padding(top = 16.dp).height(48.dp), radius = 14.dp) {
                Label("Cancel", inter(15f, 700))
            }
        }
        back?.takeUnless { waiting }?.let {
            Button(it, Modifier.fillMaxWidth().padding(top = 10.dp).height(48.dp), radius = 14.dp) {
                Label("Back", inter(15f, 700))
            }
        }
    }
}

private fun allowText(state: Permission, ask: String) = if (state == Permission.Blocked) "Open settings" else ask

/** The four violet corners around the camera window. */
@Composable
private fun CornerFrame() {
    val color = LocalColors.current.accent
    Canvas(Modifier.size(300.dp)) {
        val width = 4.dp.toPx()
        val radius = 28.dp.toPx()
        val arm = 44.dp.toPx()
        val edge = width / 2 - 2.dp.toPx()
        val far = size.width - edge
        val stroke = Stroke(width)
        // Each corner: a straight arm, a quarter circle, the other arm.
        listOf(
            Triple(Offset(edge, edge), 1f to 1f, 180f),
            Triple(Offset(far, edge), -1f to 1f, 270f),
            Triple(Offset(far, far), -1f to -1f, 0f),
            Triple(Offset(edge, far), 1f to -1f, 90f),
        ).forEach { (corner, direction, start) ->
            val (dx, dy) = direction
            val centre = Offset(corner.x + dx * radius, corner.y + dy * radius)
            drawArc(
                color, start, 90f, useCenter = false,
                topLeft = Offset(centre.x - radius, centre.y - radius),
                size = Size(radius * 2, radius * 2), style = stroke,
            )
            drawLine(color, Offset(centre.x, corner.y), Offset(corner.x + dx * arm, corner.y), width)
            drawLine(color, Offset(corner.x, centre.y), Offset(corner.x, corner.y + dy * arm), width)
        }
    }
}
