package app.tether.phone

import app.tether.phone.link.Answer
import app.tether.phone.link.Answers
import app.tether.phone.link.CameraAnswers
import app.tether.phone.link.CameraCall
import app.tether.phone.link.CameraInfo
import app.tether.phone.link.CameraView
import app.tether.phone.link.ChosenCamera
import app.tether.phone.link.LinkCode
import app.tether.phone.link.PhotoAsk
import app.tether.phone.link.WokenAll
import org.junit.Assert.assertEquals
import org.junit.Test

/** The core's answers about the camera, as docs/camera.md shows them. */
class CameraLinkTest {
    private fun woken(text: String) = CameraAnswers.wokenAll("""{"ok":$text}""")

    @Test
    fun a_call_is_read() {
        assertEquals(
            Answer.Ok(WokenAll(null, null, CameraCall(1798812000123, "0", 1280, 720, 30))),
            woken("""{"ring":null,"paused":null,"camera":{"call":1798812000123,"width":1280,"height":720,"fps":30,"lens":"0"}}"""),
        )
        assertEquals(
            Answer.Ok(WokenAll(7, true, CameraCall(0))),
            woken("""{"ring":7,"paused":true,"camera":{"call":0,"width":0,"height":0,"fps":0}}"""),
        )
        assertEquals(Answer.Ok(WokenAll(null, null, null)), woken("""{"ring":null,"paused":null,"camera":null}"""))
    }

    @Test
    fun a_size_of_a_later_pc_is_no_reason_to_miss_the_call() {
        assertEquals(
            Answer.Ok(WokenAll(null, null, CameraCall(7, "0", 1280, 720, 30))),
            woken("""{"camera":{"call":7,"width":3840,"height":2160,"fps":120,"lens":"0"}}"""),
        )
    }

    @Test
    fun a_rate_that_is_held() {
        assertEquals(
            Answer.Ok(WokenAll(null, null, CameraCall(7, "0", 1920, 1080, 60, steady = true))),
            woken("""{"camera":{"call":7,"width":1920,"height":1080,"fps":60,"steady":true,"lens":"0"}}"""),
        )
        fun info(fps: Int, more: String) =
            CameraAnswers.info("""{"ok":{"lens":"0","width":1280,"height":720,"fps":$fps,"bitrate":4000000$more}}""")
        for (fps in listOf(15, 24, 30, 60)) {
            val info = CameraInfo("0", 1280, 720, fps, 4_000_000, steady = true)
            assertEquals(Answer.Ok(info), info(fps, ""","steady":true"""))
        }
        assertEquals(Answer.Ok(CameraInfo("0", 1280, 720, 30, 4_000_000)), info(30, ""","steady":false"""))
        assertEquals(Answer.Error(LinkCode.Protocol), info(25, ""","steady":true"""))
    }

    @Test
    fun what_the_pc_wants_is_a_size_that_a_phone_can_tell() {
        fun info(width: Int, height: Int, bits: Int) =
            CameraAnswers.info("""{"ok":{"lens":"0.2","width":$width,"height":$height,"fps":30,"bitrate":$bits}}""")
        assertEquals(Answer.Ok(CameraInfo("0.2", 1280, 720, 30, 4_000_000)), info(1280, 720, 4_000_000))
        assertEquals(Answer.Ok(CameraInfo("0.2", 3840, 2160, 30, 28_000_000)), info(3840, 2160, 28_000_000))
        for ((w, h) in listOf(1920 to 1440, 320 to 180, 15360 to 8640, 1281 to 720)) {
            assertEquals(Answer.Error(LinkCode.Protocol), info(w, h, 8_000_000))
        }
        assertEquals(Answer.Error(LinkCode.Protocol), info(1280, 720, 0))
        assertEquals(Answer.Error(LinkCode.CameraGone), CameraAnswers.info("""{"error":"camera_gone"}"""))
    }

    @Test
    fun a_photo_that_is_wanted_and_the_time_of_each_picture() {
        assertEquals(Answer.Ok(PhotoAsk(3, 1798812000123)), CameraAnswers.photo("""{"ok":{"photo":3,"call":1798812000123}}"""))
        assertEquals(Answer.Ok(null), CameraAnswers.photo("""{"ok":null}"""))
        val info = """{"ok":{"lens":"0","width":1280,"height":720,"fps":30,"bitrate":4000000,"times":true}}"""
        assertEquals(Answer.Ok(CameraInfo("0", 1280, 720, 30, 4_000_000, times = true)), CameraAnswers.info(info))
        val sound = CameraAnswers.info(info.replace("times", "sound"))
        assertEquals(Answer.Ok(CameraInfo("0", 1280, 720, 30, 4_000_000, sound = true)), sound)
    }

    @Test
    fun which_part_of_the_picture() {
        fun view(more: String) = (CameraAnswers.info(
            """{"ok":{"lens":"0","width":1280,"height":720,"fps":30,"bitrate":4000000$more}}""",
        ) as Answer.Ok).value.view
        assertEquals(CameraView(250, -1000, 40), view(""","zoom":250,"x":-1000,"y":40"""))
        assertEquals(CameraView(100, 0, 0), view(""))
        assertEquals(CameraView(3000, 1000, -1000), view(""","zoom":99999999999,"x":5000,"y":-5000"""))
    }

    @Test
    fun which_device_is_the_camera() {
        val state = (Answers.state(
            """{"ok":{"camera":true,"camera_chosen":{"here":false,"name":"My tablet"},"camera_front":false}}""",
        ) as Answer.Ok).value
        assertEquals(ChosenCamera(false, "My tablet"), state.cameraChosen)
        assertEquals(false, state.cameraFront)
        val kept = Answers.storedState(state.toJson())!!
        assertEquals(state.cameraChosen to state.cameraFront, kept.cameraChosen to kept.cameraFront)
        val none = (Answers.state("""{"ok":{"camera":true}}""") as Answer.Ok).value
        assertEquals(null to null, none.cameraChosen to none.cameraFront)
    }

    @Test
    fun an_older_pc_says_nothing_of_a_camera() {
        fun camera(text: String) = (Answers.state("""{"ok":$text}""") as Answer.Ok).value.camera
        assertEquals(null, camera("{}"))
        assertEquals(null, camera("""{"camera":null}"""))
        assertEquals(false, camera("""{"camera":false}"""))
        assertEquals(true, Answers.storedState((Answers.state("""{"ok":{"camera":true}}""") as Answer.Ok).value.toJson())!!.camera)
    }
}
