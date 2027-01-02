package app.tether.phone.camera

import android.graphics.SurfaceTexture
import android.opengl.EGL14
import android.opengl.EGLConfig
import android.opengl.EGLContext
import android.opengl.EGLDisplay
import android.opengl.EGLExt
import android.opengl.EGLSurface
import android.opengl.GLES11Ext
import android.opengl.GLES20
import android.os.Handler
import android.os.HandlerThread
import android.os.Process
import android.os.SystemClock
import android.view.Surface
import app.tether.phone.link.CameraView
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * [Cutter] with OpenGL, for one way from the camera to the encoder. It has a thread of its own: drawing waits for the
 * encoder when that is full, and the camera's thread is the one that empties it.
 */
class GlCutter(private val handler: Handler, private val events: Cutter.Events) : Cutter {
    private class Trouble(val name: String) : RuntimeException(name)

    private lateinit var thread: HandlerThread
    private lateinit var own: Handler
    @Volatile private var view = CameraView()
    @Volatile private var stopped = false

    // From here on only on its own thread.
    private var display: EGLDisplay? = null
    private var config: EGLConfig? = null
    private var context: EGLContext? = null
    /** OpenGL wants a surface also while there is nothing to draw on. */
    private var idle: EGLSurface? = null
    private var window: EGLSurface? = null
    private var size = VideoSize.FIRST
    private var from = VideoSize.FIRST
    private var to: Surface? = null
    private var source: SurfaceTexture? = null
    private var whole: Surface? = null
    private var apart = 0
    private var place = 0
    private var spot = 0
    private val stamps = Stamps()
    private val matrix = FloatArray(16)
    private val spots = floats(8)
    /** Pictures, one after the other, that did not reach the encoder. */
    private var missed = 0
    private var drew = false
    private var over = false

    override fun start(from: VideoSize, to: Surface, view: CameraView) {
        this.view = view
        thread = HandlerThread("tether-camera-cut", Process.THREAD_PRIORITY_DISPLAY).apply { start() }
        own = Handler(thread.looper)
        own.post {
            this.from = from
            this.to = to
            trying { make() }
        }
    }

    override fun look(view: CameraView) {
        this.view = view
    }

    override fun letGo(then: () -> Unit) {
        own.post {
            over = true
            closeWindow()
            handler.post(then)
        }
    }

    override fun stop() {
        if (stopped) return
        stopped = true
        own.post {
            over = true
            runCatching { end() }
            thread.quitSafely()
        }
    }

    private fun trying(what: () -> Unit) {
        try {
            if (!stopped) what()
        } catch (e: RuntimeException) {
            over = true
            val name = (e as? Trouble)?.name ?: errorName(e)
            tell { events.failed(name) }
        }
    }

    private fun tell(what: () -> Unit) {
        handler.post { if (!stopped) what() }
    }

    private fun make() {
        val display = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY)
        if (!EGL14.eglInitialize(display, IntArray(1), 0, IntArray(1), 0)) throw Trouble("EGL_DISPLAY")
        // Android counts them: the rest of the app keeps its own.
        this.display = display
        val found = arrayOfNulls<EGLConfig>(1)
        val count = IntArray(1)
        val wanted = intArrayOf(
            EGL14.EGL_RED_SIZE, 8, EGL14.EGL_GREEN_SIZE, 8, EGL14.EGL_BLUE_SIZE, 8, EGL14.EGL_ALPHA_SIZE, 8,
            EGL14.EGL_RENDERABLE_TYPE, EGL14.EGL_OPENGL_ES2_BIT,
            EGL14.EGL_SURFACE_TYPE, EGL14.EGL_WINDOW_BIT or EGL14.EGL_PBUFFER_BIT,
            EGLExt.EGL_RECORDABLE_ANDROID, 1, EGL14.EGL_NONE,
        )
        if (!EGL14.eglChooseConfig(display, wanted, 0, found, 0, 1, count, 0) || count[0] < 1) throw Trouble("EGL_CONFIG")
        config = found[0]
        val version = intArrayOf(EGL14.EGL_CONTEXT_CLIENT_VERSION, 2, EGL14.EGL_NONE)
        context = EGL14.eglCreateContext(display, config, EGL14.EGL_NO_CONTEXT, version, 0)
            .takeIf { it != null && it != EGL14.EGL_NO_CONTEXT } ?: throw Trouble("EGL_CONTEXT")
        val dot = intArrayOf(EGL14.EGL_WIDTH, 1, EGL14.EGL_HEIGHT, 1, EGL14.EGL_NONE)
        idle = EGL14.eglCreatePbufferSurface(display, config, dot, 0)
            .takeIf { it != null && it != EGL14.EGL_NO_SURFACE } ?: throw Trouble("EGL_IDLE")
        if (!use(idle)) throw Trouble("EGL_USE")

        val program = program()
        GLES20.glUseProgram(program)
        place = GLES20.glGetAttribLocation(program, "place")
        spot = GLES20.glGetAttribLocation(program, "spot")
        apart = GLES20.glGetUniformLocation(program, "apart")
        GLES20.glEnableVertexAttribArray(place)
        GLES20.glEnableVertexAttribArray(spot)
        GLES20.glVertexAttribPointer(place, 2, GLES20.GL_FLOAT, false, 0, CORNERS)

        val texture = IntArray(1).also { GLES20.glGenTextures(1, it, 0) }[0]
        GLES20.glBindTexture(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, texture)
        for ((what, value) in listOf(
            GLES20.GL_TEXTURE_MIN_FILTER to GLES20.GL_LINEAR, GLES20.GL_TEXTURE_MAG_FILTER to GLES20.GL_LINEAR,
            GLES20.GL_TEXTURE_WRAP_S to GLES20.GL_CLAMP_TO_EDGE, GLES20.GL_TEXTURE_WRAP_T to GLES20.GL_CLAMP_TO_EDGE,
        )) GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, what, value)

        val source = SurfaceTexture(texture).also { source = it }
        source.setDefaultBufferSize(from.width, from.height)
        source.setOnFrameAvailableListener({ trying(::picture) }, own)
        val whole = Surface(source).also { whole = it }
        tell { events.ready(whole) }
    }

    private fun program(): Int {
        val made = GLES20.glCreateProgram()
        for ((kind, text) in listOf(GLES20.GL_VERTEX_SHADER to VERTEX, GLES20.GL_FRAGMENT_SHADER to FRAGMENT)) {
            val shader = GLES20.glCreateShader(kind)
            GLES20.glShaderSource(shader, text)
            GLES20.glCompileShader(shader)
            val fine = IntArray(1)
            GLES20.glGetShaderiv(shader, GLES20.GL_COMPILE_STATUS, fine, 0)
            if (fine[0] == 0) throw Trouble("GL_SHADER")
            GLES20.glAttachShader(made, shader)
            // Goes with the program.
            GLES20.glDeleteShader(shader)
        }
        GLES20.glLinkProgram(made)
        val fine = IntArray(1)
        GLES20.glGetProgramiv(made, GLES20.GL_LINK_STATUS, fine, 0)
        if (fine[0] == 0) throw Trouble("GL_PROGRAM")
        return made
    }

    private fun use(surface: EGLSurface?) = EGL14.eglMakeCurrent(display, surface, surface, context)

    private fun picture() {
        val source = source ?: return
        // Taken also when it is not drawn: the camera waits for its buffers.
        source.updateTexImage()
        if (over) return
        if (window == null && !openWindow()) return miss()
        source.getTransformMatrix(matrix)
        val cut = cutOf(view)
        val between = tapsApart(cut, from, size)
        GLES20.glViewport(0, 0, size.width, size.height)
        GLES20.glUniform2f(apart, between[0], between[1])
        spots.clear()
        spots.put(corners(cut.within(matrix))).flip()
        GLES20.glVertexAttribPointer(spot, 2, GLES20.GL_FLOAT, false, 0, spots)
        GLES20.glDrawArrays(GLES20.GL_TRIANGLE_STRIP, 0, 4)
        EGLExt.eglPresentationTimeANDROID(display, window, stamps.of(source.timestamp, System.nanoTime(), SystemClock.elapsedRealtimeNanos()))
        if (!EGL14.eglSwapBuffers(display, window)) {
            closeWindow()
            return miss()
        }
        missed = 0
        if (drew) return
        drew = true
        tell(events::drew)
    }

    /** The camera may hold the encoder's surface a moment longer, and an encoder that breaks says so itself first. */
    private fun miss() {
        if (++missed >= MISSES) throw Trouble("EGL_WINDOW")
    }

    private fun openWindow(): Boolean {
        val made = EGL14.eglCreateWindowSurface(display, config, to, intArrayOf(EGL14.EGL_NONE), 0)
        if (made == null || made == EGL14.EGL_NO_SURFACE) return false
        window = made
        if (!use(made)) {
            closeWindow()
            return false
        }
        val (width, height) = IntArray(1) to IntArray(1)
        EGL14.eglQuerySurface(display, made, EGL14.EGL_WIDTH, width, 0)
        EGL14.eglQuerySurface(display, made, EGL14.EGL_HEIGHT, height, 0)
        size = VideoSize(width[0], height[0])
        return true
    }

    private fun closeWindow() {
        val old = window ?: return
        window = null
        use(idle)
        EGL14.eglDestroySurface(display, old)
    }

    /** What OpenGL has made goes with its context. */
    private fun end() {
        source?.setOnFrameAvailableListener(null, null)
        whole?.release()
        source?.release()
        whole = null
        source = null
        closeWindow()
        val display = display ?: return
        this.display = null
        EGL14.eglMakeCurrent(display, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT)
        idle?.let { EGL14.eglDestroySurface(display, it) }
        context?.let { EGL14.eglDestroyContext(display, it) }
        idle = null
        context = null
        EGL14.eglReleaseThread()
        EGL14.eglTerminate(display)
    }

    private companion object {
        /** Two seconds at 30 pictures a second. */
        const val MISSES = 60

        fun floats(count: Int) = ByteBuffer.allocateDirect(count * 4).order(ByteOrder.nativeOrder()).asFloatBuffer()
        val CORNERS = floats(8).apply { put(floatArrayOf(-1f, -1f, 1f, -1f, -1f, 1f, 1f, 1f)).flip() }

        const val VERTEX = """
            attribute vec2 place;
            attribute vec2 spot;
            varying highp vec2 at;
            void main() {
                gl_Position = vec4(place, 0.0, 1.0);
                at = spot;
            }"""

        const val FRAGMENT = """
            #extension GL_OES_EGL_image_external : require
            precision highp float;
            uniform samplerExternalOES whole;
            uniform vec2 apart;
            varying highp vec2 at;
            void main() {
                if (apart.x == 0.0) {
                    gl_FragColor = vec4(texture2D(whole, at).rgb, 1.0);
                } else {
                    vec2 other = vec2(apart.x, -apart.y);
                    gl_FragColor = vec4(0.25 * (texture2D(whole, at - apart).rgb + texture2D(whole, at + apart).rgb
                        + texture2D(whole, at - other).rgb + texture2D(whole, at + other).rgb), 1.0);
                }
            }"""
    }
}
