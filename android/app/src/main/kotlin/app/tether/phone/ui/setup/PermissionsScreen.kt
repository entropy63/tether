package app.tether.phone.ui.setup

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

enum class Permission {
    Allowed,
    /** Not allowed yet; the system can still ask. */
    Ask,
    /** The system will not ask again: only the settings page can change it. */
    Blocked,
}

/** The two bars at the top of first run. */
@Composable
fun Steps(done: Int, modifier: Modifier = Modifier) {
    val colors = LocalColors.current
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        repeat(2) { step ->
            Box(
                Modifier
                    .width(28.dp)
                    .height(4.dp)
                    .clip(RoundedCornerShape(4.dp))
                    .background(if (step < done) colors.accent else colors.raise),
            )
        }
    }
}

@Composable
fun PermissionsScreen(
    localNetwork: Permission,
    camera: Permission,
    allowLocalNetwork: () -> Unit,
    allowCamera: () -> Unit,
    next: () -> Unit,
    modifier: Modifier = Modifier,
    notifications: Permission = Permission.Allowed,
    allowNotifications: () -> Unit = {},
) {
    val colors = LocalColors.current
    Column(modifier.fillMaxSize().padding(horizontal = 14.dp)) {
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(top = 26.dp)) {
            Steps(1, Modifier.padding(start = 4.dp))
            Label(
                "Allow what Tether needs", inter(26f, 750),
                Modifier.padding(start = 4.dp, end = 4.dp, top = 18.dp, bottom = 8.dp),
            )
            Label(
                "Each one is used for one thing only.", inter(15f, 450, 1.45f),
                Modifier.padding(start = 4.dp, end = 4.dp, bottom = 16.dp), colors.muted,
            )
            PermissionRow(
                R.drawable.ic_wifi, "Local network", "To find and reach your PC.",
                localNetwork, allowLocalNetwork,
            )
            PermissionRow(
                R.drawable.ic_camera, "Camera", "To scan the code on your PC. Later only if you turn on PC camera.",
                camera, allowCamera,
            )
            PermissionRow(
                R.drawable.ic_bell, "Notifications", "To say when clipboard sync needs a tap from you.",
                notifications, allowNotifications,
            )
        }
        Column(Modifier.padding(start = 4.dp, end = 4.dp, bottom = 24.dp, top = 8.dp)) {
            val missing = buildList {
                if (localNetwork != Permission.Allowed) add("Without the local network, Tether cannot reach your PC.")
                if (camera != Permission.Allowed) add("Without the camera, you cannot scan the code.")
                if (notifications != Permission.Allowed) add("Without notifications, Tether cannot tell you when it needs you.")
            }
            Button(
                next, Modifier.fillMaxWidth().height(56.dp),
                kind = ButtonKind.Primary, radius = 16.dp,
            ) { Label("Continue", inter(15f, 800)) }
            Label(
                if (missing.isEmpty()) "Next, scan the code on your PC."
                else missing.joinToString(" ") + " You can continue and allow it later.",
                inter(12f, 450),
                Modifier.fillMaxWidth().padding(top = 12.dp),
                colors.muted,
                align = TextAlign.Center,
            )
        }
    }
}

@Composable
private fun PermissionRow(icon: Int, title: String, reason: String, state: Permission, allow: () -> Unit) {
    val colors = LocalColors.current
    Row(
        Modifier
            .fillMaxWidth()
            .padding(bottom = 8.dp)
            .clip(RoundedCornerShape(16.dp))
            .background(colors.card)
            .padding(12.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier.size(44.dp).clip(RoundedCornerShape(10.dp)).background(colors.raise),
            contentAlignment = Alignment.Center,
        ) { Glyph(icon, 22.dp, colors.icon) }
        Column(Modifier.weight(1f)) {
            Label(title, inter(14.5f, 650))
            Label(reason, inter(12.5f, 450, 1.35f), Modifier.padding(top = 2.dp), colors.muted)
        }
        if (state == Permission.Allowed) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                Glyph(R.drawable.ic_check, 16.dp, colors.ok)
                Label("Allowed", inter(12.5f, 700), color = colors.ok)
            }
        } else {
            Button(allow, kind = ButtonKind.Primary) {
                Label(if (state == Permission.Blocked) "Open settings" else "Allow", inter(13f, 700))
            }
        }
    }
}
