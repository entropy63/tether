package app.tether.phone.ui.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.tether.phone.R
import app.tether.phone.camera.CameraHooks
import app.tether.phone.ui.Button
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.TextUpTo
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter

/** Only there while the PC uses this phone's camera. */
@Composable
internal fun CameraLine(camera: CameraHooks) {
    val state by camera.state.collectAsStateWithLifecycle()
    if (state.on) CameraLine(camera::stop, camera::flip)
}

@Composable
internal fun CameraLine(stop: () -> Unit, flip: () -> Unit) = Row(
    Modifier.fillMaxWidth().padding(start = 4.dp, end = 4.dp, bottom = 2.dp),
    Arrangement.spacedBy(8.dp),
    Alignment.CenterVertically,
) {
    Glyph(R.drawable.ic_camera, 20.dp, LocalColors.current.accent)
    Label(
        stringResource(R.string.camera_on), inter(14f, 650),
        Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite },
    )
    TextUpTo {
        for ((text, what) in listOf(R.string.camera_stop to stop, R.string.camera_flip to flip)) {
            Button(what, Modifier.heightIn(min = 48.dp).widthIn(min = 48.dp), radius = 12.dp) {
                Label(stringResource(text), inter(13f, 700), lines = 1)
            }
        }
    }
}
