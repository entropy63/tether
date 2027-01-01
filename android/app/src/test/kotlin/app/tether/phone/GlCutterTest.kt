package app.tether.phone

import android.graphics.SurfaceTexture
import android.opengl.EGL14
import android.opengl.EGLConfig
import android.opengl.EGLContext
import android.opengl.EGLDisplay
import android.opengl.EGLSurface
import android.opengl.GLES20
import android.os.Handler
import android.os.Looper
import android.view.Surface
import app.tether.phone.camera.Cutter
import app.tether.phone.camera.GlCutter
import app.tether.phone.camera.VideoSize
import app.tether.phone.link.CameraView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicInteger

/** Counts what of EGL is there, and fails where the test wants it. Nothing is drawn: there is no graphics card here. */
@Implements(EGL14::class)
class CountingEgl {
    companion object {
        val displays = AtomicInteger()
        val contexts = AtomicInteger()
        val surfaces = AtomicInteger()
        val swaps = AtomicInteger()
        /** How many of the next windows cannot be had. */
        val noWindows = AtomicInteger()
        @Volatile var noDisplay = false
        @Volatile var noSwap = false
        fun reset() {
            listOf(displays, contexts, surfaces, swaps, noWindows).forEach { it.set(0) }
            noDisplay = false
            noSwap = false
        }

        /** Any handle will do. */
        private inline fun <reified T> some(): T =
            T::class.java.getDeclaredConstructor(Long::class.javaPrimitiveType).apply { isAccessible = true }.newInstance(7L)

        @JvmStatic @Implementation
        fun eglGetDisplay(which: Int): EGLDisplay = some()

        @JvmStatic @Implementation
        fun eglChooseConfig(
            display: EGLDisplay?, list: IntArray?, at: Int, configs: Array<EGLConfig?>, from: Int, size: Int, count: IntArray, to: Int,
        ): Boolean {
            configs[from] = some()
            count[to] = 1
            return true
        }

        @JvmStatic @Implementation
        fun eglMakeCurrent(display: EGLDisplay?, draw: EGLSurface?, read: EGLSurface?, context: EGLContext?) = true

        @JvmStatic @Implementation
        fun eglInitialize(display: EGLDisplay?, major: IntArray?, at: Int, minor: IntArray?, and: Int): Boolean {
            if (noDisplay) return false
            displays.incrementAndGet()
            return true
        }

        @JvmStatic @Implementation
        fun eglTerminate(display: EGLDisplay?): Boolean = true.also { displays.decrementAndGet() }

        @JvmStatic @Implementation
        fun eglCreateContext(display: EGLDisplay?, config: EGLConfig?, share: EGLContext?, list: IntArray?, at: Int): EGLContext {
            contexts.incrementAndGet()
            return some()
        }

        @JvmStatic @Implementation
        fun eglDestroyContext(display: EGLDisplay?, context: EGLContext?): Boolean = true.also { contexts.decrementAndGet() }

        @JvmStatic @Implementation
        fun eglCreatePbufferSurface(display: EGLDisplay?, config: EGLConfig?, list: IntArray?, at: Int): EGLSurface {
            surfaces.incrementAndGet()
            return some()
        }

        @JvmStatic @Implementation
        fun eglCreateWindowSurface(display: EGLDisplay?, config: EGLConfig?, window: Any?, list: IntArray?, at: Int): EGLSurface? {
            if (noWindows.getAndUpdate { maxOf(it - 1, 0) } > 0) return null
            surfaces.incrementAndGet()
            return some()
        }

        @JvmStatic @Implementation
        fun eglDestroySurface(display: EGLDisplay?, surface: EGLSurface?): Boolean = true.also { surfaces.decrementAndGet() }

        @JvmStatic @Implementation
        fun eglQuerySurface(display: EGLDisplay?, surface: EGLSurface?, what: Int, value: IntArray, at: Int): Boolean {
            value[at] = if (what == EGL14.EGL_WIDTH) 1280 else 720
            return true
        }

        @JvmStatic @Implementation
        fun eglSwapBuffers(display: EGLDisplay?, surface: EGLSurface?): Boolean {
            if (!noSwap) swaps.incrementAndGet()
            return !noSwap
        }
    }
}

/** The pictures come from here instead of a camera. */
@Implements(SurfaceTexture::class, isInAndroidSdk = false)
class HandMadePictures {
    companion object {
        @Volatile var listener: Pair<SurfaceTexture.OnFrameAvailableListener, Handler>? = null
        @Volatile var size: Pair<Int, Int>? = null
        val taken = AtomicInteger()
        val released = AtomicInteger()
    }

    @Implementation
    fun setOnFrameAvailableListener(listener: SurfaceTexture.OnFrameAvailableListener?, handler: Handler?) {
        Companion.listener = if (listener != null && handler != null) listener to handler else null
    }

    @Implementation
    fun setDefaultBufferSize(width: Int, height: Int) {
        size = width to height
    }

    @Implementation
    fun updateTexImage() {
        taken.incrementAndGet()
    }

    @Implementation
    fun getTransformMatrix(matrix: FloatArray) = android.opengl.Matrix.setIdentityM(matrix, 0)

    @Implementation
    fun getTimestamp() = taken.get() * 33_000_000L

    @Implementation
    fun release() {
        released.incrementAndGet()
    }
}

/** The life of the drawing: what is made is given back, whatever happens in between. */
@RunWith(RobolectricTestRunner::class)
@Config(shadows = [CountingEgl::class, HandMadePictures::class])
class GlCutterTest {
    private val main = shadowOf(Looper.getMainLooper())
    private val said = CopyOnWriteArrayList<String>()
    private val encoder = Surface(SurfaceTexture(0))

    private val cutter by lazy {
        GlCutter(Handler(Looper.getMainLooper()), object : Cutter.Events {
            override fun ready(whole: Surface) {
                said += "ready"
            }

            override fun drew() {
                said += "drew"
            }

            override fun failed(error: String) {
                said += error
            }
        })
    }

    @Before
    fun count() {
        CountingEgl.reset()
        HandMadePictures.listener = null
        HandMadePictures.taken.set(0)
        HandMadePictures.released.set(0)
    }

    private fun until(what: String, met: () -> Boolean) {
        val end = System.currentTimeMillis() + 10_000
        while (true) {
            main.idle()
            if (met()) return
            check(System.currentTimeMillis() < end) { "not reached: $what, $said" }
            Thread.sleep(2)
        }
    }

    private fun thread() = Thread.getAllStackTraces().keys.any { it.name == "tether-camera-cut" }

    private fun start() {
        cutter.start(VideoSize(3840, 2160), encoder, CameraView(300, 500, 0))
        until("an answer") { said.isNotEmpty() }
    }

    private fun picture(count: Int = 1) = repeat(count) {
        val before = HandMadePictures.taken.get()
        HandMadePictures.listener?.let { (listener, handler) -> handler.post { listener.onFrameAvailable(null) } }
        until("a picture taken") { HandMadePictures.taken.get() > before }
    }

    private fun assertNothingLeft() {
        cutter.stop()
        until("the thread's end") { !thread() }
        assertEquals("displays, contexts, surfaces", listOf(0, 0, 0), listOf(CountingEgl.displays, CountingEgl.contexts, CountingEgl.surfaces).map { it.get() })
        assertEquals(null, HandMadePictures.listener)
    }

    @Test
    fun draws_every_picture_and_gives_everything_back() {
        start()
        assertEquals(listOf("ready"), said.toList())
        assertEquals(3840 to 2160, HandMadePictures.size)
        assertEquals("the encoder is not touched before there is something to draw", 1, CountingEgl.surfaces.get())
        picture(5)
        until("drew") { "drew" in said }
        until("all drawn") { CountingEgl.swaps.get() == 5 }
        assertEquals("told once", listOf("ready", "drew"), said.toList())
        assertNothingLeft()
        assertEquals(1, HandMadePictures.released.get())
    }

    @Test
    fun the_camera_may_hold_the_encoder_a_moment_longer() {
        CountingEgl.noWindows.set(3)
        start()
        picture(4)
        until("drew") { "drew" in said }
        assertEquals(1, CountingEgl.swaps.get())
        assertNothingLeft()
    }

    @Test
    fun lets_go_of_the_encoder_but_still_takes_the_pictures() {
        start()
        picture()
        var free = false
        cutter.letGo { free = true }
        until("free") { free }
        assertEquals(1, CountingEgl.surfaces.get())
        picture(3)
        assertEquals(1, CountingEgl.swaps.get())
        assertEquals(1, CountingEgl.surfaces.get())
        assertNothingLeft()
    }

    @Test
    fun without_opengl_it_says_so() {
        CountingEgl.noDisplay = true
        start()
        assertEquals(listOf("EGL_DISPLAY"), said.toList())
        var free = false
        cutter.letGo { free = true }
        until("free all the same") { free }
        assertNothingLeft()
    }

    @Test
    fun an_encoder_that_takes_nothing_is_told_after_a_while_and_once() {
        start()
        picture()
        CountingEgl.noSwap = true
        picture(30)
        assertFalse("EGL_WINDOW" in said)
        CountingEgl.noSwap = false
        picture()
        CountingEgl.noSwap = true
        picture(70)
        until("told") { "EGL_WINDOW" in said }
        picture(5)
        main.idle()
        assertEquals(listOf("ready", "drew", "EGL_WINDOW"), said.toList())
        assertNothingLeft()
    }

    @Test
    fun stopped_at_once_nothing_is_told() {
        cutter.start(VideoSize(1920, 1080), encoder, CameraView(200, 1, 1))
        cutter.stop()
        until("the thread's end") { !thread() }
        main.idle()
        assertEquals(emptyList<String>(), said.toList())
        assertNothingLeft()
        assertTrue(GLES20.glGetError() == 0)
    }
}
