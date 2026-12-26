package app.tether.phone.ui.apps

import app.tether.phone.apps.AppsUi
import app.tether.phone.apps.Said
import app.tether.phone.link.PcApp
import java.text.Normalizer
import java.util.Locale

/** One place in the grid. */
sealed interface Cell {
    val key: String

    data class Heading(override val key: String, val text: String) : Cell

    /** An app may be there twice: pinned, and among all. */
    data class App(val app: PcApp, val pinned: Boolean) : Cell {
        override val key = (if (pinned) "pin " else "app ") + app.id
    }
}

private val MARKS = Regex("\\p{Mn}+")

/** For comparing: without capitals and accents. */
fun plain(text: String): String =
    Normalizer.normalize(text, Normalizer.Form.NFKD).replace(MARKS, "").lowercase(Locale.ROOT)

/** Every word of [query] is somewhere in the name. */
fun found(apps: List<PcApp>, query: String): List<PcApp> {
    val words = plain(query).split(' ').filter { it.isNotEmpty() }
    return apps.filter { app -> plain(app.name).let { name -> words.all { it in name } } }
}

fun foundText(count: Int): String = when (count) {
    0 -> "No app with that name"
    1 -> "1 app"
    else -> "$count apps"
}

fun cells(apps: List<PcApp>, pins: List<String>, query: String): List<Cell> = buildList {
    if (query.isNotBlank()) {
        val found = found(apps, query)
        add(Cell.Heading("found", foundText(found.size)))
        found.mapTo(this) { Cell.App(it, pinned = false) }
        return@buildList
    }
    if (apps.isEmpty()) return@buildList
    val byId = apps.associateBy { it.id }
    // One whose app is gone comes back with it.
    val pinned = pins.mapNotNull(byId::get)
    if (pinned.isNotEmpty()) {
        add(Cell.Heading("pinned", "Pinned"))
        pinned.mapTo(this) { Cell.App(it, pinned = true) }
    }
    add(Cell.Heading("all", "All apps"))
    apps.mapTo(this) { Cell.App(it, pinned = false) }
}

/** The apps on the screen, those of about one more screen below, and a few above. */
fun soonSeen(cells: List<Cell>, first: Int, last: Int): List<String> {
    val shown = last - first + 1
    return ((first..last) + (last + 1..last + shown) + (first - shown / 3 until first))
        .mapNotNull { (cells.getOrNull(it) as? Cell.App)?.app?.id }.distinct()
}

fun saidText(said: Said, pc: String): String = when (said) {
    is Said.Opening -> "Opening ${said.name} on $pc"
    Said.Locked -> "$pc is locked. Unlock it first."
    is Said.Gone -> "${said.name} is no longer on $pc"
    is Said.Refused -> "$pc could not open ${said.name}"
    Said.NoAnswer -> "$pc did not answer"
}

/** Whether the PC can be asked now. */
enum class Reach { Online, Connecting, Away }

/** The page's own words while it has no apps to show. */
fun noAppsText(ui: AppsUi, reach: Reach, pc: String): String? = when {
    !ui.looked || !ui.apps.isNullOrEmpty() -> null
    ui.apps != null -> "$pc has no apps to show."
    reach == Reach.Connecting -> "Connecting to $pc…"
    reach == Reach.Away -> "Can't reach $pc. Its apps show here once it is back."
    ui.lost -> "$pc did not answer. Trying again."
    else -> "Reading the apps of $pc…"
}

/** What is said for as long as the PC cannot be asked and its last list is shown. */
fun oldListText(reach: Reach, pc: String): String? = when (reach) {
    Reach.Online -> null
    Reach.Connecting -> "Connecting to $pc…"
    Reach.Away -> "Can't reach $pc. These are its apps from last time."
}
