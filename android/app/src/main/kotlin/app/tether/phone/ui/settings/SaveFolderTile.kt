package app.tether.phone.ui.settings

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import androidx.lifecycle.compose.LifecycleResumeEffect
import app.tether.phone.R
import app.tether.phone.clip.Clipboard
import app.tether.phone.clip.SaveIn
import app.tether.phone.clip.TRANSFER_FOLDER
import app.tether.phone.ui.Button
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.Sheet
import app.tether.phone.ui.Tile
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import kotlinx.coroutines.launch

data class SaveFolderUi(
    val where: SaveIn = SaveIn.Tether,
    val reachable: Boolean = true,
    /** What came of the folder chooser, if nothing. */
    val said: String? = null,
)

class SaveFolderActions(
    val choose: (SaveIn) -> Unit = {},
    /** Opens Android's folder chooser. */
    val another: () -> Unit = {},
)

class SaveFolderSettings(val ui: SaveFolderUi, val actions: SaveFolderActions)

/** Folders of this device and its cards only, which is where a file can be checked after saving. */
private object PickFolder : ActivityResultContracts.OpenDocumentTree() {
    override fun createIntent(context: Context, input: Uri?): Intent =
        super.createIntent(context, input).putExtra(Intent.EXTRA_LOCAL_ONLY, true)
}

/** The folder is looked at only while the page is [shown]. */
@Composable
fun rememberSaveFolder(clipboard: Clipboard, where: SaveIn, shown: Boolean): SaveFolderSettings {
    val scope = rememberCoroutineScope()
    var reachable by remember(where) { mutableStateOf(true) }
    var said by remember(where, shown) { mutableStateOf<String?>(null) }
    var looks by remember { mutableIntStateOf(0) }
    LifecycleResumeEffect(Unit) {
        looks++
        onPauseOrDispose {}
    }
    LaunchedEffect(where, shown, looks) { if (shown) reachable = clipboard.folderReachable() }
    val pick = rememberLauncherForActivityResult(PickFolder) { tree ->
        if (tree != null) {
            scope.launch {
                said = if (clipboard.saveIn(tree)) null else "Tether cannot save in that folder. Choose another one."
                reachable = clipboard.folderReachable()
            }
        }
    }
    return SaveFolderSettings(
        SaveFolderUi(where, reachable, said),
        SaveFolderActions(
            choose = { scope.launch { clipboard.saveIn(it) } },
            another = {
                try {
                    pick.launch((where as? SaveIn.Folder)?.tree?.toUri())
                } catch (_: ActivityNotFoundException) {
                    said = "Android's folder chooser is not there."
                }
            },
        ),
    )
}

@Composable
internal fun SaveFolderTile(ui: SaveFolderUi, actions: SaveFolderActions) {
    val colors = LocalColors.current
    var choosing by rememberSaveable { mutableStateOf(false) }
    Tile(Modifier.fillMaxWidth(), padding = PaddingValues(0.dp)) {
        Row(
            Modifier
                .fillMaxWidth()
                .clickable(role = Role.Button) { choosing = true }
                .heightIn(min = 64.dp)
                .padding(horizontal = 16.dp, vertical = 13.dp),
            Arrangement.spacedBy(14.dp), Alignment.CenterVertically,
        ) {
            Glyph(R.drawable.ic_folder, 22.dp, colors.icon)
            Words("Save files from your PC in", ui.where.name, Modifier.weight(1f))
            Glyph(R.drawable.ic_chevron, 18.dp, colors.muted)
        }
        val problem = ui.said
            ?: "This folder cannot be reached. Until it can, files go to $TRANSFER_FOLDER.".takeIf { !ui.reachable }
        if (problem != null) {
            Column(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 14.dp), Arrangement.spacedBy(10.dp)) {
                Label(
                    problem, inter(12f, 550, 1.4f),
                    Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite }, colors.warn,
                )
                Button(actions.another, Modifier.heightIn(min = 48.dp), radius = 12.dp) {
                    Label("Choose again", inter(13f, 700))
                }
            }
        }
    }
    if (choosing) {
        Sheet(onDismiss = { choosing = false }) {
            SaveFolderContent(
                ui.where,
                choose = {
                    choosing = false
                    actions.choose(it)
                },
                another = {
                    choosing = false
                    actions.another()
                },
            )
        }
    }
}

@Composable
internal fun ColumnScope.SaveFolderContent(where: SaveIn, choose: (SaveIn) -> Unit, another: () -> Unit) {
    Label("Save files from your PC in", inter(20f, 700))
    Label(
        "Counts for files that come from now on. Saved ones stay where they are.",
        inter(13f, 450, 1.4f), Modifier.padding(top = 6.dp, bottom = 10.dp), LocalColors.current.muted,
    )
    Column(Modifier.selectableGroup()) {
        Place("Download", null, where == SaveIn.Download) { choose(SaveIn.Download) }
        Place(TRANSFER_FOLDER, null, where == SaveIn.Tether) { choose(SaveIn.Tether) }
        Place("Another folder…", (where as? SaveIn.Folder)?.name, where is SaveIn.Folder, another)
    }
}

@Composable
private fun Place(name: String, now: String?, on: Boolean, choose: () -> Unit) {
    val colors = LocalColors.current
    Box(Modifier.fillMaxWidth().height(1.dp).background(colors.line))
    Row(
        Modifier
            .fillMaxWidth()
            .selectable(on, role = Role.RadioButton, onClick = choose)
            .heightIn(min = 56.dp)
            .padding(horizontal = 4.dp, vertical = 10.dp),
        Arrangement.spacedBy(14.dp), Alignment.CenterVertically,
    ) {
        Box(Modifier.size(20.dp).border(2.dp, if (on) colors.accent else colors.muted, CircleShape), Alignment.Center) {
            if (on) Box(Modifier.size(10.dp).clip(CircleShape).background(colors.accent))
        }
        Column(Modifier.weight(1f)) {
            // The whole width: from right to left a dot at the end would break the line early. So too above.
            Label(name, inter(14f, 650), Modifier.fillMaxWidth())
            if (now != null) Label(now, inter(12f, 450), Modifier.padding(top = 2.dp), colors.muted)
        }
    }
}
