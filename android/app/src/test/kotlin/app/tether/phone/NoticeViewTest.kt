package app.tether.phone

import android.app.KeyguardManager
import android.app.Notification
import android.content.Context
import android.content.res.Configuration
import android.os.Looper
import android.view.View
import android.view.View.MeasureSpec
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.TextView
import app.tether.phone.clip.Notices
import app.tether.phone.clip.SyncStatus
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowToast

/** The running notice as Android puts it together, folded and unfolded. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w360dp-h780dp-xhdpi")
class NoticeViewTest {
    private val app = RuntimeEnvironment.getApplication() as TetherApp
    private val notices = Notices(app)
    private val keyguard = shadowOf(app.getSystemService(KeyguardManager::class.java))

    @After
    fun unlocked() = keyguard.setIsDeviceLocked(false)

    private val icons = listOf(R.id.notice_sound, R.id.notice_sync, R.id.notice_hide)
    private fun icons(view: View) = icons.mapNotNull { view.findViewById<View>(it) }.filter { it.isShown(view) }
    private fun said(view: View) = icons(view).map { it.contentDescription.toString() }

    private fun View.isShown(root: View): Boolean =
        visibility == View.VISIBLE && (this === root || (parent as? View)?.isShown(root) != false)

    private fun drawn(notification: Notification, open: Boolean = false, night: Boolean = false, text: Float = 1f, wide: Int = WIDE) =
        noticeView(app, notification, open, night, text, wide)

    @Test
    fun folded_it_has_a_button_for_each_with_its_name() {
        val on = drawn(notices.service(SyncStatus.Synced, true))
        assertEquals(listOf("Audio off", "Sync off", "Hide"), said(on))
        assertEquals("Clipboard sync", on.findViewById<TextView>(R.id.notice_title).text.toString())
        assertEquals("Synced with the PC", on.findViewById<TextView>(R.id.notice_line).text.toString())
        assertEquals("Audio on", said(drawn(notices.service(SyncStatus.Synced, false))).first())
        // Unknown, or not connected.
        assertEquals(listOf("Sync off", "Hide"), said(drawn(notices.service(SyncStatus.Synced, null))))
        assertEquals(listOf("Sync off", "Hide"), said(drawn(notices.service(SyncStatus.Waiting, true))))
    }

    @Test
    fun on_a_locked_phone_only_hide_is_left() {
        assertEquals(listOf("Hide"), said(drawn(notices.service(SyncStatus.Synced, true, locked = true))))
        // The labelled ones ask for unlocking by themselves.
        assertEquals(3, notices.service(SyncStatus.Synced, true, locked = true).actions.size)
    }

    @Test
    fun unfolded_the_icons_are_not_there_a_second_time() {
        val open = drawn(notices.service(SyncStatus.Synced, true), open = true)
        assertEquals(emptyList<String>(), said(open))
        assertEquals("Synced with the PC", open.findViewById<TextView>(R.id.notice_line).text.toString())
        val labels = texts(open)
        for (label in listOf("Hide", "Sync off", "Audio off")) assertEquals(label, 1, labels.count { it == label })
    }

    private fun texts(view: View): List<String> = when (view) {
        is TextView -> listOf(view.text.toString())
        is ViewGroup -> (0 until view.childCount).flatMap { texts(view.getChildAt(it)) }
        else -> emptyList()
    }

    /** Everything is read, and nothing is on top of another or outside. */
    private fun fits(view: View, case: String) {
        val title = view.findViewById<TextView>(R.id.notice_title)
        val line = view.findViewById<TextView>(R.id.notice_line)
        for (each in listOf(title, line)) {
            val laid = each.layout
            assertEquals("$case: ${each.text} is whole", each.text.toString(), laid.text.toString())
            for (i in 0 until laid.lineCount) assertEquals("$case: ${each.text}", 0, laid.getEllipsisCount(i))
            assertTrue("$case: ${each.text} is not cut off below", laid.height <= each.height)
        }
        val density = view.resources.displayMetrics.density
        for (icon in icons(view)) {
            assertTrue("$case: ${icon.width}", icon.width >= 40 * density && icon.height >= 48 * density)
            assertTrue("$case: ${icon.contentDescription} inside", icon.right <= (icon.parent as View).width)
        }
        val row = line.parent.parent as View
        assertTrue("$case: ${row.height}", row.height <= 48 * density)
    }

    @Test
    fun folded_everything_is_read_on_a_narrow_phone_also_in_large_text() {
        for (text in listOf(1f, 1.3f, 2f)) {
            for (status in SyncStatus.entries) fits(drawn(notices.service(status, true), text = text), "$status at $text")
            fits(drawn(notices.service(SyncStatus.Synced, true, swipe = true), text = text), "swipe at $text")
            val locked = notices.service(SyncStatus.Synced, true, locked = true, swipe = true)
            assertEquals("Unlock, then swipe away to hide it", drawn(locked).findViewById<TextView>(R.id.notice_line).text.toString())
            for (open in listOf(false, true)) fits(drawn(locked, open, text = text), "locked swipe, unfolded $open, at $text")
        }
    }

    @Test
    fun its_colours_follow_the_phone_and_not_the_app() {
        for (night in listOf(false, true)) {
            val view = drawn(notices.service(SyncStatus.Synced, true), night = night)
            val icon = view.findViewById<android.widget.ImageView>(R.id.notice_hide).imageTintList!!.defaultColor
            for (color in listOf(view.findViewById<TextView>(R.id.notice_title).currentTextColor, icon)) {
                val light = android.graphics.Color.luminance(color)
                assertTrue("night $night: $light", if (night) light > 0.5f else light < 0.2f)
            }
        }
    }

    private fun press(id: Int, notification: Notification) {
        ShadowToast.reset()
        assertTrue(drawn(notification).findViewById<View>(id).performClick())
        // The work behind the sound runs off the main thread.
        repeat(50) {
            shadowOf(Looper.getMainLooper()).idle()
            if (ShadowToast.getTextOfLatestToast() != null) return
            Thread.sleep(10)
        }
    }

    @Test
    fun the_icons_do_what_they_say() {
        val notification = notices.service(SyncStatus.Synced, true)
        press(R.id.notice_sound, notification)
        // There is no PC here, which is as far as it gets.
        assertEquals("Cannot reach the PC", ShadowToast.getTextOfLatestToast())
        press(R.id.notice_sync, notification)
        assertEquals(false, app.settings.prefs.value.sync)
    }

    @Test
    fun an_icon_left_from_before_the_lock_does_nothing() {
        val notification = notices.service(SyncStatus.Synced, true)
        keyguard.setIsDeviceLocked(true)
        press(R.id.notice_sound, notification)
        assertNull(ShadowToast.getTextOfLatestToast())
        press(R.id.notice_sync, notification)
        assertEquals(true, app.settings.prefs.value.sync)
        // The labelled one comes only after Android has had the phone unlocked: it is taken as it is.
        notification.actions.first { it.title == "Sync off" }.actionIntent.send()
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals(false, app.settings.prefs.value.sync)
    }

    companion object {
        /** What the notice has of a phone of 360 dp. */
        const val WIDE = 336
    }
}

/**
 * [notification] as the system draws it: Android's own frame around Tether's part, with the
 * colours of the phone, day or [night], and the text size of the phone.
 */
fun noticeView(app: Context, notification: Notification, open: Boolean, night: Boolean, text: Float, wide: Int): View {
    val mode = if (night) Configuration.UI_MODE_NIGHT_YES else Configuration.UI_MODE_NIGHT_NO
    val phone = app.createConfigurationContext(
        Configuration(app.resources.configuration).apply {
            uiMode = uiMode and Configuration.UI_MODE_NIGHT_MASK.inv() or mode
            fontScale = text
        },
    )
    val builder = Notification.Builder.recoverBuilder(phone, notification)
    val views = if (open) builder.createBigContentView() else builder.createContentView()
    val frame = FrameLayout(phone)
    val view = views.apply(phone, frame)
    frame.addView(view)
    val density = phone.resources.displayMetrics.density
    frame.measure(
        MeasureSpec.makeMeasureSpec((wide * density).toInt(), MeasureSpec.EXACTLY),
        MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED),
    )
    frame.layout(0, 0, frame.measuredWidth, frame.measuredHeight)
    return frame
}
