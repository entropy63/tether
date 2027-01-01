package app.tether.phone

import app.tether.phone.input.pad.ButtonSize
import app.tether.phone.input.pad.GamepadLayout
import app.tether.phone.input.pad.PadPart
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.hypot

/** Where the buttons of the gamepad are, by the numbers of the drawing. */
class GamepadLayoutTest {
    private fun page(
        width: Float = 824f, height: Float = 384f, size: ButtonSize = ButtonSize.Medium,
        left: Float = 0f, right: Float = 0f,
    ) = GamepadLayout.of(width, height, size, left = left, right = right)

    /** The middle of each part and half of what is drawn of it, across and down. */
    private fun drawn(l: GamepadLayout): Map<String, FloatArray> {
        val base = l.size.stickBase / 2
        val plate = l.size.plate / 2
        return mapOf(
            "LT" to floatArrayOf(l.ltX, 52f, 50f, 28f), "LB" to floatArrayOf(l.lbX, 52f, 50f, 28f),
            "RT" to floatArrayOf(l.rtX, 52f, 50f, 28f), "RB" to floatArrayOf(l.rbX, 52f, 50f, 28f),
            "left rail" to floatArrayOf(l.leftRailX, 52f, 4f, 24f), "right rail" to floatArrayOf(l.rightRailX, 52f, 4f, 24f),
            "Back" to floatArrayOf(l.backX, 52f, 30f, 22f), "Start" to floatArrayOf(l.startX, 52f, 30f, 22f),
            "Guide" to floatArrayOf(l.middle, 52f, 24f, 24f),
            "left stick" to floatArrayOf(l.leftStickX, l.leftStickY, base, base),
            "right stick" to floatArrayOf(l.rightStickX, l.rightStickY, base, base),
            "D-pad" to floatArrayOf(l.dpadX, l.dpadY, 72f, 72f),
            "plate" to floatArrayOf(l.faceX, l.faceY, plate, plate),
            "Leave" to floatArrayOf(l.leaveX, l.smallY, 24f, 24f),
            "Settings" to floatArrayOf(l.settingsX, l.smallY, 24f, 24f),
        )
    }

    private val round = setOf("Guide", "left stick", "right stick", "D-pad", "plate")

    /** How far two parts are apart; below 0 they lie on each other. */
    private fun gap(a: Map.Entry<String, FloatArray>, b: Map.Entry<String, FloatArray>): Float {
        val (p, q) = a.value to b.value
        val dx = kotlin.math.abs(p[0] - q[0])
        val dy = kotlin.math.abs(p[1] - q[1])
        if (a.key in round && b.key in round) return hypot(dx, dy) - p[2] - q[2]
        if (a.key !in round && b.key !in round) return maxOf(dx - p[2] - q[2], dy - p[3] - q[3])
        val (circle, box) = if (a.key in round) p to q else q to p
        return hypot((dx - box[2]).coerceAtLeast(0f), (dy - box[3]).coerceAtLeast(0f)) - circle[2]
    }

    @Test
    fun the_numbers_of_the_drawing() {
        val l = page()
        assertEquals(1f, l.scale)
        assertEquals(listOf(90f, 734f, 216f, 608f, 334f, 490f, 412f), listOf(l.ltX, l.rtX, l.lbX, l.rbX, l.backX, l.startX, l.middle))
        assertEquals(listOf(148f, 676f), listOf(l.leftRailX, l.rightRailX))
        assertEquals(listOf(134f, 190f, 560f, 284f), listOf(l.leftStickX, l.leftStickY, l.rightStickX, l.rightStickY))
        assertEquals(listOf(264f, 284f, 690f, 190f), listOf(l.dpadX, l.dpadY, l.faceX, l.faceY))
        assertEquals(listOf(384f, 440f, 332f, 286f), listOf(l.leaveX, l.settingsX, l.smallY, l.nameY))
        val large = page(size = ButtonSize.Large)
        assertEquals(listOf(690f, 188f, 548f, 290f), listOf(large.faceX, large.faceY, large.rightStickX, large.rightStickY))
    }

    @Test
    fun a_finger_finds_what_is_drawn_under_it() {
        val l = page()
        val places = mapOf(
            PadPart.LT to (90f to 52f), PadPart.RT to (734f to 52f), PadPart.LB to (216f to 52f), PadPart.RB to (608f to 52f),
            PadPart.Back to (334f to 52f), PadPart.Guide to (412f to 52f), PadPart.Start to (490f to 52f),
            PadPart.LeftStick to (134f to 190f), PadPart.RightStick to (560f to 284f), PadPart.Dpad to (264f to 284f),
            PadPart.Face to (690f to 246f), PadPart.Leave to (384f to 332f), PadPart.Settings to (440f to 332f),
        )
        assertEquals(PadPart.entries.toSet(), places.keys)
        places.forEach { (part, at) -> assertEquals(part, l.at(at.first, at.second)) }
        // The areas of the upper row, to their edges.
        assertEquals(listOf(null, PadPart.LT, PadPart.LT, null), listOf(35.9f, 36f, 143.9f, 144f).map { l.at(it, 52f) })
        assertEquals(listOf(null, PadPart.LT, PadPart.LT, null), listOf(27.9f, 28f, 84f, 84.1f).map { l.at(90f, it) })
        assertEquals(listOf(null, PadPart.Back, PadPart.Back, null), listOf(299.9f, 300f, 367.9f, 368f).map { l.at(it, 52f) })
        assertEquals(listOf(null, PadPart.Guide, PadPart.Guide, null), listOf(379.9f, 380f, 443.9f, 444f).map { l.at(it, 52f) })
        // The whole free half is the stick's, but not the edges, where Android swipes.
        assertEquals(PadPart.LeftStick, l.at(32f, 96f))
        assertEquals(PadPart.LeftStick, l.at(400f, 120f))
        assertEquals(PadPart.RightStick, l.at(424f, 120f))
        assertEquals(PadPart.RightStick, l.at(792f, 352f))
        listOf(31f to 200f, 793f to 200f, 134f to 95f, 134f to 353f).forEach { (x, y) -> assertNull(l.at(x, y)) }
    }

    /** Every size, on phones wide and narrow, with a camera on either side. */
    @Test
    fun nothing_lies_on_something_else_or_outside() {
        for (size in ButtonSize.entries) {
            for ((width, height) in listOf(824f to 384f, 740f to 360f, 640f to 360f, 915f to 412f, 960f to 384f, 1280f to 800f)) {
                for ((left, right) in listOf(0f to 0f, 28f to 0f, 48f to 0f, 0f to 48f, 48f to 48f)) {
                    val l = page(width, height, size, left, right)
                    val name = "$size $width x $height, $left and $right taken"
                    val all = drawn(l).entries.toList()
                    for ((i, a) in all.withIndex()) {
                        for (b in all.drop(i + 1)) assertTrue("$name: ${a.key} and ${b.key}", gap(a, b) >= -0.01f)
                        val (x, y, w, h) = a.value
                        val from = (x - w) * l.scale + l.left
                        val to = (x + w) * l.scale + l.left
                        assertTrue("$name: ${a.key} at $from to $to", from >= left - 0.01f && to <= width - right + 0.01f)
                        assertTrue("$name: ${a.key}", y - h >= 0f && (y + h) * l.scale + l.top <= height + 0.01f)
                    }
                }
            }
        }
    }

    @Test
    fun another_size_of_page_keeps_the_distance_to_the_own_edge() {
        val l = page(915f, 412f)
        assertEquals(1f, l.scale)
        assertEquals(90f, l.ltX)
        assertEquals(915f - 90f, l.rtX)
        assertEquals(457.5f, l.middle)
        assertEquals(134f, l.leftStickX)
        assertEquals(412f - 194f, l.leftStickY)
        assertEquals(412f - 52f, l.smallY)
        // Too small for the drawing: all of it smaller.
        val small = page(740f, 360f)
        assertEquals(740f / 824f, small.scale, 0.001f)
        assertEquals(824f, small.width, 0.01f)
        assertEquals(small.ltX, small.x(90f * small.scale), 0.01f)
    }

    @Test
    fun the_camera_moves_only_what_it_would_cover() {
        // The hole of the drawing is in the room that is free anyway.
        assertEquals(0f, page(left = 32f).left)
        val l = page(960f, 384f, left = 48f)
        assertEquals(16f, l.left)
        assertEquals(1f, l.scale)
        assertEquals(960f - 16f, l.width)
        // Turned the other way round, it is the other side that makes room.
        val other = page(960f, 384f, right = 48f)
        assertEquals(0f, other.left)
        assertEquals(960f - 16f, other.width)
    }

    /** The rounded corners of the screen, up to 100 dp of them, cover no button. */
    @Test
    fun rounded_corners_are_clear() {
        val l = page()
        for (radius in listOf(20f, 40f, 60f, 100f)) {
            for (box in drawn(l).filterKeys { it !in round }.values) {
                // A button's own corners have 14 dp at least.
                for (x in listOf(box[0] - box[2] + 14f, box[0] + box[2] - 14f)) for (y in listOf(box[1] - box[3] + 14f, box[1] + box[3] - 14f)) {
                    val dx = (radius - minOf(x, 824f - x)).coerceAtLeast(0f)
                    val dy = (radius - minOf(y, 384f - y)).coerceAtLeast(0f)
                    if (dx > 0 && dy > 0) assertTrue("$radius: $x, $y", hypot(dx, dy) + 14f <= radius)
                }
            }
        }
    }
}
