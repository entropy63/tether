package app.tether.phone.find

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.ThisDevice
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

@Composable
fun RingScreen(pcName: String, stop: () -> Unit, modifier: Modifier = Modifier) {
    val colors = LocalColors.current
    // The one thing that moves by itself. It stands still when animations are off.
    val pulse by rememberInfiniteTransition("ringing").animateFloat(
        initialValue = 1f,
        targetValue = 1.08f,
        animationSpec = infiniteRepeatable(tween(600, easing = LinearEasing), RepeatMode.Reverse),
        label = "pulse",
    )
    Column(
        modifier.fillMaxSize().padding(horizontal = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        // The button is measured first; the picture and the words take what is left.
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
            val room = maxHeight
            // Smaller in a short window, and left out where it would push the words away.
            val art = minOf(280.dp, room - 150.dp)
            Column(
                Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).heightIn(min = room),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                if (art >= 120.dp) {
                    Box(Modifier.size(art), contentAlignment = Alignment.Center) {
                        val scale = art / 280.dp
                        listOf(260 to 0.25f, 200 to 0.45f, 140 to 0.65f).forEach { (size, alpha) ->
                            Box(
                                Modifier
                                    .size(size.dp * scale)
                                    .graphicsLayer {
                                        scaleX = pulse
                                        scaleY = pulse
                                    }
                                    .border(2.dp, colors.accent.copy(alpha = alpha), CircleShape),
                            )
                        }
                        Box(
                            Modifier.size(96.dp * scale).clip(CircleShape).background(colors.accent),
                            contentAlignment = Alignment.Center,
                        ) { Glyph(R.drawable.ic_ring, 48.dp * scale, colors.onAccent) }
                    }
                    Spacer(Modifier.height(minOf(48.dp, (room - art) / 4)))
                }
                // A PC's name never pushes the Stop button off the screen.
                Label("$pcName is looking\nfor this ${ThisDevice.word}", inter(26f, 750), align = TextAlign.Center, lines = 4)
                Label(
                    "Ringing at full volume", inter(15f, 450), Modifier.padding(top = 10.dp), colors.muted,
                    TextAlign.Center,
                )
            }
        }
        Button(
            stop,
            Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 36.dp).heightIn(min = 56.dp),
            kind = ButtonKind.Primary,
            radius = 16.dp,
        ) { Label("Stop ringing", inter(15f, 800), align = TextAlign.Center) }
    }
}
