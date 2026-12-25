package app.tether.copyprobe

import android.content.Context

/** What was noticed. Times, names of system classes and lengths: never what was copied. */
class Results(context: Context) {
    private val prefs = context.getSharedPreferences("results", Context.MODE_PRIVATE)

    val lines: List<String> get() = prefs.getString("lines", "")!!.lines().filter(String::isNotEmpty)

    /** The stamp of the last copy that was noticed. */
    var lastStamp: Long
        get() = prefs.getLong("stamp", 0)
        set(value) = prefs.edit().putLong("stamp", value).apply()

    fun add(line: String) =
        prefs.edit().putString("lines", (listOf(line) + lines).take(KEEP).joinToString("\n")).apply()

    fun clear() = prefs.edit().remove("lines").apply()

    private companion object {
        const val KEEP = 100
    }
}
