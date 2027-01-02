package app.tether.phone

import app.tether.phone.camera.CameraFacts
import app.tether.phone.camera.CameraFacts.Facing
import app.tether.phone.camera.LensKind
import app.tether.phone.camera.Part
import app.tether.phone.camera.VideoSize
import app.tether.phone.camera.lensesOf
import app.tether.phone.camera.partOf
import app.tether.phone.link.CameraView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Android's list of cameras made into lenses, for made-up devices. */
class LensesTest {
    private val upTo4k = listOf(
        3840 to 2160, 2560 to 1440, 1920 to 1080, 1280 to 720, 960 to 540, 640 to 360,
        // Not 16:9, and smaller than anything that is offered.
        1920 to 1440, 1440 to 1080, 640 to 480, 176 to 144, 320 to 180,
    )
    private val upTo1080 = upTo4k.filter { it.second <= 1080 }

    private fun camera(
        id: String, facing: Facing, mm: Float, sizes: List<Pair<Int, Int>> = upTo4k, rate: Double = 30.0,
        ordinary: Boolean = true, orientation: Int = if (facing == Facing.Front) 270 else 90,
        behind: List<CameraFacts> = emptyList(), crop: Float = 8f, moves: Boolean = true,
        across: ClosedFloatingPointRange<Float>? = null, cropsBehind: Boolean = false,
        holds: List<Int> = emptyList(), fast: List<Pair<Int, Int>> = emptyList(),
    ) = CameraFacts(
        // As if every sensor were of the old film's size: then [mm] is what makers write on the box.
        id, facing, ordinary, mm, 36f, 24f, orientation,
        sizes.map { (w, h) -> VideoSize(w, h) to rate }, crop, moves, across, cropsBehind, behind, holds,
        fast.map { (w, h) -> VideoSize(w, h) },
    )

    private fun everything(size: VideoSize, fps: Int) = size.pixels <= 3840L * 2160 && fps <= 60

    @Test
    fun the_rates_at_which_a_lens_can_be_held() {
        fun rates(camera: CameraFacts, encodes: (VideoSize, Int) -> Boolean = ::everything) =
            lensesOf(listOf(camera), encodes).all.associate { lens -> lens.id to lens.rates.map { it.fps to it.most } }
        // As the phone's and the tablet's own cameras say it.
        assertEquals(
            mapOf("0" to listOf(15 to 2160, 24 to 2160, 30 to 2160)),
            rates(camera("0", Facing.Back, 23f, holds = listOf(30, 10, 15, 24))),
        )
        assertEquals(
            mapOf("1" to listOf(15 to 1080, 30 to 1080)), rates(camera("1", Facing.Front, 25f, upTo1080, holds = listOf(10, 15, 30))),
        )
        assertEquals(mapOf("0" to emptyList<Pair<Int, Int>>()), rates(camera("0", Facing.Back, 23f)))
        // 60: only as large as the camera and the encoder both can, and 1080 at the most.
        val fast = camera("0", Facing.Back, 23f, holds = listOf(30, 60)).let { one ->
            one.copy(sizes = one.sizes.map { (size, _) -> size to if (size.height <= 1440) 60.0 else 30.0 })
        }
        assertEquals(mapOf("0" to listOf(30 to 2160, 60 to 1080)), rates(fast))
        assertEquals(mapOf("0" to listOf(30 to 2160, 60 to 720)), rates(fast) { size, fps -> fps <= 30 || size.height <= 720 })
        assertEquals(mapOf("0" to listOf(30 to 2160)), rates(fast) { _, fps -> fps <= 30 })
        assertEquals(mapOf("0" to listOf(30 to 2160)), rates(camera("0", Facing.Back, 23f, holds = listOf(30, 60))))
        // One behind another: the one that is opened must do it too.
        val behind = listOf(camera("2", Facing.Back, 13f, holds = listOf(15, 24, 30)))
        assertEquals(
            listOf(15 to 2160, 30 to 2160),
            rates(camera("0", Facing.Back, 23f, behind = behind, holds = listOf(15, 30)))["0.2"],
        )
    }

    @Test
    fun sixty_that_android_does_not_list() {
        fun rates(camera: CameraFacts, encodes: (VideoSize, Int) -> Boolean = ::everything) =
            lensesOf(listOf(camera), encodes).all.single().rates.map { it.fps to it.most }
        val listed = listOf(10, 15, 24, 30)
        // As the phone's main camera says it: 30 at the most, and 120 in high-speed sessions.
        val main = camera("0", Facing.Back, 23f, holds = listed, fast = listOf(1280 to 720, 1920 to 1080, 3840 to 2160))
        assertEquals(listOf(15 to 2160, 24 to 2160, 30 to 2160, 60 to 1080), rates(main))
        assertEquals(60 to 720, rates(main.copy(fast = listOf(VideoSize(1280, 720)))).last())
        assertEquals("the encoder cannot", 30 to 2160, rates(main) { _, fps -> fps <= 30 }.last())
        // As the long lenses and the tablet: no such sessions.
        assertEquals(30 to 2160, rates(main.copy(fast = emptyList())).last())
    }

    @Test
    fun a_lens_that_did_not_do_sixty_is_told_without_it() {
        val fast = camera("0", Facing.Back, 23f, holds = listOf(30, 60), fast = listOf(1280 to 720))
        val found = lensesOf(listOf(fast, fast.copy(id = "1", facing = Facing.Front)), ::everything)
        val told = found.without(setOf("0", "9"))
        assertEquals(mapOf("0" to listOf(30), "1" to listOf(30, 60)), told.all.associate { it.id to it.rates.map { rate -> rate.fps } })
        assertEquals(found, found.without(emptySet()))
    }

    @Test
    fun a_phone_with_four_lenses_and_a_front_camera() {
        val found = lensesOf(
            listOf(
                camera("0", Facing.Back, 23f), camera("1", Facing.Front, 25f, upTo1080), camera("2", Facing.Back, 13f),
                camera("5", Facing.Back, 69f), camera("6", Facing.Back, 230f, upTo1080),
            ),
            ::everything,
        )
        assertEquals(
            listOf(
                Triple("2", LensKind.Wide, 0.6f), Triple("0", LensKind.Main, 1f), Triple("5", LensKind.Tele, 3f),
                Triple("6", LensKind.Tele, 10f), Triple("1", LensKind.Front, 1f),
            ),
            found.all.map { Triple(it.id, it.kind, it.zoom) },
        )
        assertEquals(VideoSize.STEPS, found.all[1].sizes)
        assertEquals(VideoSize.STEPS.take(4), found.all[3].sizes)
        assertEquals(270, found.all.last().sensor)
        assertTrue(found.all.all { it.behind == null })
    }

    @Test
    fun lenses_behind_one_camera_are_found_and_the_main_one_is_not_named_twice() {
        val parts = listOf(
            camera("3", Facing.Back, 23f), camera("2", Facing.Back, 13f, upTo1080), camera("4", Facing.Back, 69f),
        )
        val found = lensesOf(
            listOf(camera("0", Facing.Back, 23f, behind = parts), camera("1", Facing.Front, 25f)), ::everything,
        )
        assertEquals(listOf("0.2", "0", "0.4", "1"), found.all.map { it.id })
        assertEquals(listOf("0" to "2", "0" to null, "0" to "4", "1" to null), found.all.map { it.camera to it.behind })
        assertEquals(VideoSize(1920, 1080), found.all.first().sizes.last())
    }

    @Test
    fun a_device_with_one_camera_uses_it_for_both_sides() {
        val found = lensesOf(listOf(camera("0", Facing.Front, 28f, upTo1080)), ::everything)
        assertEquals(listOf(LensKind.Front), found.all.map { it.kind })
        assertEquals("0", found.pick(null)!!.id)
        assertEquals("0", found.instead(found.all.single()).id)
        assertNull(lensesOf(emptyList(), ::everything).pick(null))
    }

    @Test
    fun a_tablet_with_two_on_the_back_and_a_front_camera_that_lists_itself_twice() {
        val found = lensesOf(
            listOf(
                camera("0", Facing.Back, 26f), camera("1", Facing.Front, 18f, orientation = 0),
                // The same front camera with its edges cut off a little.
                camera("3", Facing.Front, 19f), camera("2", Facing.Back, 15f, upTo1080),
            ),
            ::everything,
        )
        assertEquals(listOf("2", "0", "1"), found.all.map { it.id })
        assertEquals(0, found.all.last().sensor)
    }

    @Test
    fun what_gives_no_video_is_no_lens() {
        val found = lensesOf(
            listOf(
                camera("0", Facing.Back, 23f),
                camera("2", Facing.Back, 13f, sizes = listOf(640 to 480)),
                camera("3", Facing.Back, 69f, rate = 24.0),
                camera("4", Facing.Back, 100f, ordinary = false),
                // It does not say what it sees.
                camera("5", Facing.Back, 0f),
            ),
            ::everything,
        )
        assertEquals(listOf("0"), found.all.map { it.id })
    }

    @Test
    fun only_sizes_that_the_encoder_can_do_as_well() {
        val large = upTo4k + (7680 to 4320)
        fun sizes(encodes: (VideoSize, Int) -> Boolean) =
            lensesOf(listOf(camera("0", Facing.Back, 23f, large)), encodes).all.single().sizes
        assertEquals(VideoSize.STEPS + VideoSize(7680, 4320), sizes { _, _ -> true })
        assertEquals(VideoSize.STEPS, sizes(::everything))
        assertEquals(VideoSize.STEPS.take(3), sizes { size, _ -> size.height <= 720 })
    }

    @Test
    fun as_the_pc_is_told() {
        val found = lensesOf(
            listOf(
                camera("0", Facing.Back, 23f, listOf(1920 to 1080, 1280 to 720)), camera("1", Facing.Front, 25f, listOf(1280 to 720), crop = 4f, holds = listOf(15, 30)),
                camera("2", Facing.Back, 13f, listOf(640 to 360), crop = 10f, moves = false),
                // A name that the PC would not take.
                camera("the long one of them", Facing.Back, 69f),
            ),
            ::everything,
        )
        assertEquals(
            """[{"id":"2","front":false,"kind":"wide","zoom":60,"most":800,"sizes":[360]},""" +
                """{"id":"0","front":false,"kind":"main","zoom":100,"most":800,"moves":true,"sizes":[720,1080]},""" +
                """{"id":"1","front":true,"kind":"front","zoom":100,"most":400,"moves":true,"sizes":[720],""" +
                """"rates":[{"fps":15,"most":720},{"fps":30,"most":720}]}]""",
            found.toJson(),
        )
        assertEquals("[]", lensesOf(emptyList(), ::everything).toJson())
    }

    private val parts = listOf(
        camera("2", Facing.Back, 13f), camera("3", Facing.Back, 23f), camera("4", Facing.Back, 69f),
    )

    @Test
    fun all_of_a_side_together() {
        val found = lensesOf(
            listOf(
                camera("0", Facing.Back, 23f, listOf(1280 to 720), behind = parts, across = 0.6f..30f),
                camera("1", Facing.Front, 25f, listOf(1280 to 720)),
            ),
            ::everything,
        )
        assertEquals(listOf("0.2", "0", "0.4", "0+", "1"), found.all.map { it.id })
        val auto = found.all[3]
        assertEquals(LensKind.Auto, auto.kind)
        assertEquals("0" to null, auto.camera to auto.behind)
        assertTrue(
            """{"id":"0+","front":false,"kind":"auto","zoom":100,"least":60,"most":3000,"sizes":[720]}""" in found.toJson(),
        )
        // In place of it the main one, and it is never what stands in for another.
        assertEquals("0", found.instead(auto).id)
        assertEquals(CameraView(60), auto.within(CameraView(20, 500, 500)))
    }

    @Test
    fun together_only_if_one_camera_reaches_all_of_them() {
        fun autos(across: ClosedFloatingPointRange<Float>?, others: List<CameraFacts> = emptyList(), behind: List<CameraFacts> = parts) =
            lensesOf(listOf(camera("0", Facing.Back, 23f, behind = behind, across = across)) + others, ::everything)
                .all.count { it.kind == LensKind.Auto }
        assertEquals(1, autos(0.6f..10f))
        assertEquals("not said to be several in one", 0, autos(null))
        assertEquals("not as wide as the widest", 0, autos(1f..10f))
        assertEquals("not as long as the longest", 0, autos(0.6f..2f))
        assertEquals("one that is a camera of its own counts too", 0, autos(0.6f..5f, listOf(camera("7", Facing.Back, 230f))))
        assertEquals("there is only one", 0, autos(0.6f..10f, behind = emptyList()))
    }

    @Test
    fun one_lens_is_zoomed_only_as_far_as_it_stays_that_lens() {
        fun most(vararg of: CameraFacts) = lensesOf(of.toList(), ::everything).all.associate { it.id to (it.most to it.moves) }
        // At 3 Android would go over to the long one.
        assertEquals(294 to true, most(camera("0", Facing.Back, 23f, behind = parts))["0"])
        assertEquals(mapOf("0" to (800 to true)), most(camera("0", Facing.Back, 23f, crop = 20f)))
        assertEquals(mapOf("0" to (400 to false)), most(camera("0", Facing.Back, 23f, crop = 4f, moves = false)))
        assertEquals("nothing to move in", mapOf("0" to (100 to false)), most(camera("0", Facing.Back, 23f, crop = 1f)))
        // Behind another camera not every phone lets its picture be cut.
        assertEquals(100 to false, most(camera("0", Facing.Back, 23f, behind = parts))["0.4"])
        val cut = parts.map { it.copy(cropsBehind = true) }
        assertEquals(800 to true, most(camera("0", Facing.Back, 23f, behind = cut))["0.4"])
    }

    @Test
    fun only_what_the_lens_can() {
        val whole = CameraView(500, 300, -300)
        val lens = lensesOf(listOf(camera("0", Facing.Back, 23f, crop = 4f)), ::everything).all.single()
        assertEquals(CameraView(400, 300, -300), lens.within(whole))
        assertEquals(CameraView(400, 0, 0), lens.copy(moves = false).within(whole))
        assertEquals(CameraView(100, 0, 0), lens.copy(moves = false, most = 100).within(whole))
    }

    /** What Android sends of a part: the 16:9 in its middle. */
    private fun seen(part: Part): List<Double> {
        val (w, h) = minOf(part.width.toDouble(), part.height * 16.0 / 9) to minOf(part.height.toDouble(), part.width * 9.0 / 16)
        val (x, y) = part.left + part.width / 2.0 to part.top + part.height / 2.0
        return listOf(x - w / 2, y - h / 2, x + w / 2, y + h / 2)
    }

    @Test
    fun the_part_at_the_edges_and_corners() {
        // An ordinary sensor, one that is wider than the picture, and one of its shape.
        for ((w, h) in listOf(4000 to 3000, 4000 to 2000, 3840 to 2160, 4079 to 3071)) {
            assertEquals(Part(0, 0, w, h), partOf(w, h, CameraView()))
            assertEquals("all of it cannot be moved", Part(0, 0, w, h), partOf(w, h, CameraView(100, 1000, -1000)))
            val all = seen(Part(0, 0, w, h))
            for (zoom in listOf(101, 250, 800)) for (x in -1000..1000 step 500) for (y in -1000..1000 step 500) {
                val name = "$w x $h, $zoom at $x, $y"
                val part = partOf(w, h, CameraView(zoom, x, y))
                assertTrue(name, part.left >= 0 && part.top >= 0 && part.left + part.width <= w && part.top + part.height <= h)
                val now = seen(part)
                val (wide, high) = all[2] - all[0] to all[3] - all[1]
                assertEquals(name, wide * 100 / zoom, now[2] - now[0], 2.0)
                // As docs/camera.md says where its middle is.
                assertEquals(name, all[0] + wide * (0.5 + x / 1000.0 * (1 - 100.0 / zoom) / 2), (now[0] + now[2]) / 2, 2.0)
                assertEquals(name, all[1] + high * (0.5 + y / 1000.0 * (1 - 100.0 / zoom) / 2), (now[1] + now[3]) / 2, 2.0)
                if (x == -1000) assertEquals(name, all[0], now[0], 2.0)
                if (x == 1000) assertEquals(name, all[2], now[2], 2.0)
                if (y == -1000) assertEquals(name, all[1], now[1], 2.0)
                if (y == 1000) assertEquals(name, all[3], now[3], 2.0)
            }
        }
        assertEquals(Part(1000, 750, 2000, 1500), partOf(4000, 3000, CameraView(200)))
    }

    @Test
    fun never_more_than_eight_and_the_main_ones_stay() {
        val many = (1..12).map { camera("x$it", Facing.Back, 30f * it) } + camera("f", Facing.Front, 25f)
        val found = lensesOf(many, ::everything)
        assertEquals(8, found.all.size)
        assertTrue(found.all.any { it.id == "x1" } && found.all.any { it.id == "f" })
    }

    @Test
    fun a_lens_or_size_that_is_gone_becomes_the_main_one_and_the_next_smaller() {
        val found = lensesOf(
            listOf(camera("0", Facing.Back, 23f), camera("1", Facing.Front, 25f, listOf(1920 to 1080, 1280 to 720))), ::everything,
        )
        assertEquals("0", found.pick("0")!!.id)
        assertEquals("1", found.pick("7")!!.id)
        val front = found.pick("1")!!
        assertEquals(VideoSize(1920, 1080), front.fit(VideoSize(2560, 1440)))
        assertEquals(VideoSize(1280, 720), front.fit(VideoSize(960, 540)))
        assertEquals(VideoSize(1280, 720), front.below(VideoSize(1920, 1080)))
        assertEquals(VideoSize(1280, 720), front.below(VideoSize(1280, 720)))
    }
}
