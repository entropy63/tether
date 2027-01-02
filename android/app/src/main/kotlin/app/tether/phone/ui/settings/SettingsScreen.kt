package app.tether.phone.ui.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import app.tether.phone.R
import app.tether.phone.clip.ClipAccess
import app.tether.phone.clip.CopyCheck
import app.tether.phone.clip.KeptClips
import app.tether.phone.data.ThemeChoice
import app.tether.phone.link.Phase
import app.tether.phone.quick.QuickTile
import app.tether.phone.ui.BottomFade
import app.tether.phone.ui.Button
import app.tether.phone.ui.ButtonKind
import app.tether.phone.ui.Choice
import app.tether.phone.ui.ConfirmSheet
import app.tether.phone.ui.Dot
import app.tether.phone.ui.Glyph
import app.tether.phone.ui.Label
import app.tether.phone.ui.LocalBottomCover
import app.tether.phone.ui.HEADER_UNDER_TEXT
import app.tether.phone.ui.PAGE_TITLE
import app.tether.phone.ui.PageHeader
import app.tether.phone.ui.StopRow
import app.tether.phone.ui.StopWords
import app.tether.phone.ui.SwitchKnob
import app.tether.phone.ui.ThisDevice
import app.tether.phone.ui.Tile
import app.tether.phone.ui.TileTitle
import app.tether.phone.ui.clip.SetupActions
import app.tether.phone.ui.clip.SyncSetup
import app.tether.phone.ui.home.statusText
import app.tether.phone.ui.theme.LocalColors
import app.tether.phone.ui.theme.inter
import app.tether.phone.widget.PlacedSmall
import app.tether.phone.widget.SmallKind
import app.tether.phone.widget.WidgetButton
import app.tether.phone.widget.WidgetButtons
import java.text.DateFormat
import java.util.Date

data class SettingsUi(
    val theme: ThemeChoice,
    val widgetButtons: List<WidgetButton>,
    val pcName: String,
    val phase: Phase,
    /** Wall time of pairing, if known. */
    val pairedAt: Long?,
    val version: String,
    val localNetworkMissing: Boolean,
    val sync: Boolean = true,
    /** Tether is stopped in the background; the switches show what comes back. */
    val stopped: Boolean = false,
    val dots: Boolean = true,
    val lockHistory: Boolean = true,
    /** The phone has a screen lock, which the history lock needs. */
    val screenLock: Boolean = true,
    val access: ClipAccess,
    val copy: CopyCheck = CopyCheck(),
    val widgetsPlaced: Int = 0,
    val smallWidgets: List<PlacedSmall> = emptyList(),
    val pcSound: Boolean = true,
    /** The person wants the PC to show the song, and whether Android lets it. */
    val pcSong: Boolean = false,
    val songAllowed: Boolean = false,
    /** `null` hides it: the PC knows of no downloads. */
    val tellDownloads: Boolean? = null,
    /** What Android answered to the last "Add". */
    val tileSaid: String? = null,
    /** Away addresses the PC has named, and one entered by hand. */
    val awayFromPc: List<String> = emptyList(),
    val awayByHand: String = "",
    /** The other computer that can wake the PC, and what came of asking it. */
    val wakeHelper: String = "",
    val helperSaid: HelperSaid? = null,
    /** `null` hides the tile. */
    val addDevice: AddDevice? = null,
    /** The box "Sound" on Home. */
    val wideSound: Boolean = false,
    val saveFolder: SaveFolderUi = SaveFolderUi(),
    /** `null` hides the group. */
    val camera: CameraUi? = null,
    /** When the clipboard history from before the update was set aside, while it is kept. */
    val kept: KeptClips = KeptClips(),
)

class SettingsActions(
    val theme: (ThemeChoice) -> Unit = {},
    val toggleWidgetButton: (WidgetButton) -> Unit = {},
    val removePc: () -> Unit = {},
    val allowLocalNetwork: () -> Unit = {},
    val sync: (Boolean) -> Unit = {},
    val stop: (Boolean) -> Unit = {},
    val dots: (Boolean) -> Unit = {},
    val lockHistory: (Boolean) -> Unit = {},
    val setup: SetupActions = SetupActions(),
    val checkCopies: () -> Unit = {},
    val tryOtherWays: () -> Unit = {},
    /** Asks for a widget on the home screen; `false` if Android would not. */
    val addWidget: () -> Boolean = { false },
    val addSmall: (SmallKind, List<WidgetButton>) -> Boolean = { _, _ -> false },
    val changeSmall: (Int, List<WidgetButton>) -> Unit = { _, _ -> },
    val pcSound: (Boolean) -> Unit = {},
    val pcSong: (Boolean) -> Unit = {},
    val tellDownloads: (Boolean) -> Unit = {},
    val addTile: (QuickTile) -> Unit = {},
    val saveAway: (String) -> Unit = {},
    val saveHelper: (String) -> Unit = {},
    val addDevice: () -> Unit = {},
    val editHome: () -> Unit = {},
    val wideSound: (Boolean) -> Unit = {},
    val saveFolder: SaveFolderActions = SaveFolderActions(),
    val camera: CameraActions = CameraActions(),
    val goBack: () -> Unit = {},
    val deleteKept: (after: Boolean) -> Unit = {},
)

@Composable
fun SettingsScreen(ui: SettingsUi, actions: SettingsActions, modifier: Modifier = Modifier) {
    val colors = LocalColors.current
    var removing by rememberSaveable { mutableStateOf(false) }
    var goingBack by rememberSaveable { mutableStateOf(false) }
    var deletingCopy by rememberSaveable { mutableStateOf(false) }
    var deletingAfter by rememberSaveable { mutableStateOf(false) }
    Box(modifier.fillMaxSize()) {
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(start = 14.dp, end = 14.dp, top = 6.dp, bottom = 20.dp + LocalBottomCover.current),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            PageHeader(under = HEADER_UNDER_TEXT, spaced = 10.dp) { Label("Settings", PAGE_TITLE) }

            if (ui.localNetworkMissing) {
                Tile(Modifier.fillMaxWidth()) {
                    Label("Local network access is off, so Tether cannot reach your PC.", inter(14f, 550))
                    Spacer(Modifier.height(12.dp))
                    Button(actions.allowLocalNetwork, kind = ButtonKind.Primary) { Label("Allow", inter(13f, 700)) }
                }
            }

            HomeTile(ui.wideSound, actions.editHome, actions.wideSound)

            Tile(Modifier.fillMaxWidth(), padding = PaddingValues(0.dp)) {
                SwitchRow(
                    "Sync with PC", if (ui.stopped) StopWords.WAITS else "Copies appear on both devices.",
                    ui.sync, actions.sync,
                )
                Divider()
                StopRow(ui.stopped, downloads = ui.tellDownloads != null, camera = ui.camera?.on == true, actions.stop)
                Divider()
                SwitchRow(
                    "Let the PC control this ${ThisDevice.word}'s sound",
                    when {
                        ui.stopped -> StopWords.WAITS
                        ui.sync -> "Play, pause, skip and volume."
                        else -> "Works only while Sync with PC is on."
                    },
                    ui.pcSound, actions.pcSound,
                )
                Divider()
                SongRow(ui, actions.pcSong)
                Divider()
                SwitchRow(
                    "Show passwords as dots",
                    if (ui.screenLock) "Fingerprint to show one." else "Press Show to see one.",
                    ui.dots, actions.dots,
                )
                Divider()
                SwitchRow(
                    "Lock history with fingerprint",
                    if (ui.screenLock) "Asked when you open the clipboard." else "Set a screen lock on this ${ThisDevice.word} first.",
                    ui.lockHistory, actions.lockHistory,
                )
            }

            ui.kept.before?.let { at ->
                KeptTile("Clipboard before the update", at, { goingBack = true }) { deletingCopy = true }
            }
            ui.kept.after?.let { at -> KeptTile("Clipboard from after the update", at) { deletingAfter = true } }

            SaveFolderTile(ui.saveFolder, actions.saveFolder)

            ui.tellDownloads?.let { on ->
                Tile(Modifier.fillMaxWidth(), padding = PaddingValues(0.dp)) {
                    Box(Modifier.padding(start = 16.dp, top = 14.dp)) { TileTitle("Downloads") }
                    SwitchRow(
                        "Tell me when a download finishes",
                        when {
                            ui.stopped -> StopWords.WAITS
                            ui.sync -> "A notice on this ${ThisDevice.word}. It names no file."
                            else -> "Works only while Sync with PC is on."
                        },
                        on, actions.tellDownloads,
                    )
                }
            }

            ui.camera?.let { CameraTile(it, actions.camera) }
            AwayTile(ui.awayFromPc, ui.awayByHand, actions.saveAway)
            WakeTile(ui.wakeHelper, ui.helperSaid, actions.saveHelper)

            QuickSettingsTile(ui.tileSaid, actions.addTile)

            SyncSetup(ui.access, actions.setup, folding = false)

            CopyCheckTile(ui.copy, actions.checkCopies, actions.tryOtherWays, noticer = actions.setup.noticer)

            ThemeTile(ui.theme, actions.theme)

            Tile(Modifier.fillMaxWidth()) {
                TileTitle("Paired PC")
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Box(
                        Modifier.size(44.dp).clip(RoundedCornerShape(10.dp)).background(colors.raise),
                        contentAlignment = Alignment.Center,
                    ) { Glyph(R.drawable.ic_monitor, 22.dp, colors.icon) }
                    Column(Modifier.weight(1f)) {
                        Label(ui.pcName, inter(14f, 650))
                        Row(Modifier.padding(top = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                            Dot(if (ui.phase == Phase.Online) colors.ok else colors.muted)
                            val now = if (ui.phase == Phase.Online) "Connected" else statusText(ui.phase)
                            val since = ui.pairedAt?.let {
                                " · paired " + DateFormat.getDateInstance(DateFormat.MEDIUM).format(Date(it))
                            }.orEmpty()
                            Label(now + since, inter(12f, 450), Modifier.padding(start = 6.dp), colors.muted)
                        }
                    }
                }
                Button(
                    { removing = true },
                    Modifier.fillMaxWidth().padding(top = 12.dp),
                    kind = ButtonKind.Danger,
                    padding = PaddingValues(12.dp),
                ) {
                    Glyph(R.drawable.ic_trash, 16.dp)
                    Label("Remove this PC", inter(13f, 700))
                }
            }

            ui.addDevice?.let { AddDeviceTile(it, actions.addDevice) }

            WidgetTile(ui.widgetButtons, ui.widgetsPlaced, actions.addWidget, actions.toggleWidgetButton)
            SmallWidgetTile(ui.smallWidgets, actions.addSmall, actions.changeSmall)

            Tile(Modifier.fillMaxWidth()) {
                Row {
                    Label("Version", inter(14f, 550), Modifier.weight(1f))
                    Label(ui.version, inter(14f, 450), color = colors.muted)
                }
            }
        }
        BottomFade()
    }

    if (goingBack && ui.kept.before != null) {
        ConfirmSheet(
            R.drawable.ic_clipboard,
            "Put the old clipboard back?",
            "Turn off \"Sync with phone\" on the PC first. This ${ThisDevice.word}'s clipboard goes back to " +
                "${day(ui.kept.before)}. What you copied since then leaves the list, and files " +
                "deleted since then do not come back. Your clipboard of today is kept aside for 14 days, then deleted.",
            "Put back",
            onCancel = { goingBack = false },
            onConfirm = {
                goingBack = false
                actions.goBack()
            },
        )
    }

    if (deletingCopy && ui.kept.before != null) {
        ConfirmSheet(
            R.drawable.ic_trash,
            "Delete the clipboard from before the update?",
            "It still holds what was deleted since, passwords too. After this there is no way back to it. " +
                "Your clipboard of today stays, and other devices keep theirs.",
            "Delete now",
            onCancel = { deletingCopy = false },
            onConfirm = {
                deletingCopy = false
                actions.deleteKept(false)
            },
        )
    }

    if (deletingAfter && ui.kept.after != null) {
        ConfirmSheet(
            R.drawable.ic_trash,
            "Delete the clipboard from after the update?",
            "It holds what you copied before you put the old one back, passwords too. After this there is no way to " +
                "it. Your clipboard of today stays, and other devices keep theirs.",
            "Delete now",
            onCancel = { deletingAfter = false },
            onConfirm = {
                deletingAfter = false
                actions.deleteKept(true)
            },
        )
    }

    if (removing) {
        ConfirmSheet(
            R.drawable.ic_trash,
            "Remove ${ui.pcName}?",
            "This ${ThisDevice.word} forgets the PC. To use it again, scan a new code.",
            "Remove",
            onCancel = { removing = false },
            onConfirm = {
                removing = false
                actions.removePc()
            },
        )
    }
}

private const val COPY_KEPT_MS = 14 * 24 * 60 * 60_000L

private fun day(at: Long) = DateFormat.getDateInstance(DateFormat.MEDIUM).format(Date(at))

@Composable
private fun KeptTile(
    title: String,
    at: Long,
    goBack: (() -> Unit)? = null,
    delete: () -> Unit,
) = Tile(Modifier.fillMaxWidth()) {
    TileTitle(title)
    Label("Kept until ${day(at + COPY_KEPT_MS)}, in case something is missing.", inter(13f, 450), color = LocalColors.current.muted)
    Spacer(Modifier.height(12.dp))
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (goBack != null) Button(goBack) { Label("Put back", inter(13f, 700)) }
        Button(delete, kind = ButtonKind.Danger) { Label("Delete now", inter(13f, 700)) }
    }
}

@Composable
internal fun ThemeTile(chosen: ThemeChoice, choose: (ThemeChoice) -> Unit) {
    val names = inter(13f, 600)
    val measurer = rememberTextMeasurer()
    val widest = with(LocalDensity.current) {
        ThemeChoice.entries.maxOf { measurer.measure(it.name, names).size.width }.toDp()
    }
    val (gap, side) = 6.dp to 4.dp
    Tile(Modifier.fillMaxWidth()) {
        TileTitle("Theme")
        BoxWithConstraints {
            // Two and two where the longest name would not fit into a fourth.
            val across = if (widest + side * 2 <= (maxWidth - gap * 3) / 4) 4 else 2
            Column(verticalArrangement = Arrangement.spacedBy(gap)) {
                ThemeChoice.entries.chunked(across).forEach { row ->
                    Row(horizontalArrangement = Arrangement.spacedBy(gap)) {
                        row.forEach { choice ->
                            Choice(
                                selected = chosen == choice,
                                onClick = { choose(choice) },
                                modifier = Modifier.weight(1f),
                                padding = PaddingValues(horizontal = side, vertical = 9.dp),
                            ) { Label(choice.name, names) }
                        }
                    }
                }
            }
        }
    }
}

/** On only once Android allows it too: that is given on a page of its own. */
@Composable
private fun SongRow(ui: SettingsUi, change: (Boolean) -> Unit) = SwitchRow(
    "Show the song on your PC",
    when {
        ui.stopped -> StopWords.WAITS + " "
        ui.sync && ui.pcSound -> ""
        else -> "Works only while the two switches above are on. "
    } +
        "Android calls this notification access. Tether uses it only for the song's name and picture " +
        "and reads no notifications.",
    ui.pcSong && ui.songAllowed, change,
    help = if (!ui.pcSong || ui.songAllowed) null else "Not allowed yet. If Android says “Restricted setting”: " +
        "open App info, tap the three dots, then Allow restricted settings.",
)

@Composable
internal fun SwitchRow(
    title: String,
    why: String,
    on: Boolean,
    change: (Boolean) -> Unit,
    /** What to do when it did not come on. */
    help: String? = null,
) {
    val colors = LocalColors.current
    Row(
        Modifier
            .fillMaxWidth()
            .toggleable(value = on, role = Role.Switch, onValueChange = change)
            .padding(horizontal = 16.dp, vertical = 13.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Label(title, inter(14f, 650))
            Label(why, inter(12f, 450), Modifier.padding(top = 2.dp), colors.muted)
            if (help != null) Label(help, inter(12f, 550), Modifier.padding(top = 4.dp), colors.warn)
        }
        SwitchKnob(on)
    }
}

@Composable
internal fun Divider() {
    Box(Modifier.padding(horizontal = 16.dp).fillMaxWidth().height(1.dp).background(LocalColors.current.line))
}
