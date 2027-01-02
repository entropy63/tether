package app.tether.phone

import android.content.Context
import android.graphics.Rect
import android.graphics.SurfaceTexture
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.os.Handler
import android.os.Looper
import android.view.Surface
import app.tether.phone.camera.CameraEye
import app.tether.phone.camera.Eye
import app.tether.phone.camera.Lens
import app.tether.phone.camera.LensKind
import app.tether.phone.camera.VideoSize
import app.tether.phone.link.CameraView
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowCameraCharacteristics

/** Another surface on the camera that is open, with Robolectric's pretend camera. */
@RunWith(RobolectricTestRunner::class)
class CameraEyeTest {
    @Test
    fun another_surface_without_opening_it_anew() {
        val app = RuntimeEnvironment.getApplication()
        val facts = ShadowCameraCharacteristics.newCameraCharacteristics()
        shadowOf(facts).set(CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE, Rect(0, 0, 4000, 3000))
        shadowOf(app.getSystemService(Context.CAMERA_SERVICE) as CameraManager).addCamera("0", facts)
        val main = shadowOf(Looper.getMainLooper())
        val said = mutableListOf<String>()
        val eye = CameraEye(app, Handler(Looper.getMainLooper()), object : Eye.Events {
            override fun opened() = add("opened")
            override fun taken() = add("taken")
            override fun free() = add("free")
            override fun failed(error: String) = add(error)
            private fun add(what: String) {
                said += what
            }
        })
        val lens = Lens("0", false, LensKind.Main, 1f, VideoSize.STEPS, "0", most = 800)
        fun surface() = Surface(SurfaceTexture(0))

        eye.switch(surface(), CameraView()) { said += "too early" }
        eye.open(lens, at(30), CameraView(200), surface())
        main.idle()
        eye.switch(surface(), CameraView()) { said += "first" }
        // Before that one is ready: only the newest counts.
        eye.switch(surface(), CameraView()) { said += "second" }
        main.idle()
        assertEquals(listOf("opened", "second"), said)
        eye.switch(surface(), CameraView()) { said += "too late" }
        eye.close()
        main.idle()
        eye.switch(surface(), CameraView()) { said += "closed" }
        main.idle()
        assertEquals(listOf("opened", "second"), said)
    }
}
