package app.tether.phone

import app.tether.phone.apps.AppShelf
import app.tether.phone.data.PcStore
import app.tether.phone.data.pcId
import app.tether.phone.find.PrefsRingMemory
import app.tether.phone.link.OutputUse
import app.tether.phone.link.PcApps
import app.tether.phone.link.Phase
import app.tether.phone.screen.ScreenPrefs
import app.tether.phone.widget.WidgetButton
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import java.io.File

/** Run once, on the code of phone 0.18.0: writes `src/test/resources/phone-0.18`. Made-up values only. */
@RunWith(RobolectricTestRunner::class)
class WriteOldFilesTest {
    @Test
    fun write() {
        val to = File(System.getProperty("user.dir")!!, "src/test/resources/phone-0.18")
        assumeTrue(!to.exists())
        val app = RuntimeEnvironment.getApplication() as TetherApp
        val root = app.noBackupFilesDir
        val store = PcStore(File(root, "pc"), FlipBox(), clock = { 1_790_000_000_000 })
        store.saveIdentity("a made-up key of the phone".encodeToByteArray())
        val record = """{"pc":"${"5a".repeat(32)}","name":"My-PC","port":47821,"addresses":["192.168.77.10"],""" +
            """"wake":[{"mac":"02:00:00:00:00:01","broadcast":"192.168.77.255"}],"away":["100.101.102.103"],"last":"192.168.77.10:47821"}"""
        store.savePaired(record)
        store.saveAwayByHand("my-pc.example.ts.net")
        store.saveWakeHelper("100.101.102.104")
        store.saveLastState(SampleState)
        store.saveOutputUse(OutputUse("headphones", "speakers"))
        store.saveStatus(Phase.Online)
        val id = pcId(record)!!
        val shelf = AppShelf(File(root, "apps"), File(app.cacheDir, "apps")) { listOf(id) }
        shelf.saveList(id, PcApps(7, SampleApps))
        shelf.savePins(id, listOf(SampleApps.first().id))
        // As ClipboardEngine.pairingStamp writes it.
        File(root, "clip").mkdirs()
        File(root, "clip/pairing").writeText("\"${"5a".repeat(32)}\" ${store.pairedAt()}")
        File(root, "clip/sync.json").writeText("""{"made":"up"}""")
        PrefsRingMemory(app).setSeen("", 1001)
        ScreenPrefs(app).apply { on = true; match = true }
        app.settings.setWidgetButtons(listOf(WidgetButton.Wake, WidgetButton.Lock))
        app.settings.setSmallWidget(12, listOf(WidgetButton.ShutDown))
        app.settings.setSetupSeen()
        app.getSharedPreferences("camera", 0).edit().putLong("stopped", 77).commit()
        root.copyRecursively(File(to, "no_backup"))
        for (name in listOf("find", "screen", "settings", "camera")) {
            val all = app.getSharedPreferences(name, 0).all.toSortedMap()
            File(to, "prefs/$name.txt").apply { parentFile!!.mkdirs() }
                .writeText(all.entries.joinToString("") { (key, value) -> "${value!!::class.simpleName} $key=$value\n" })
        }
    }
}
