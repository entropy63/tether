package app.tether.phone.camera

import android.os.Handler
import android.view.Surface
import app.tether.phone.link.CameraView

/*
 * Moving a picture that is zoomed in, on a camera that zooms only into the middle: it gives its whole picture, and
 * Tether cuts the part out. That costs warmth, so the camera does it alone for as long as the part is in the middle.
 */

/** A part of a picture, in shares of its width and height from the left upper corner. */
data class Cut(val left: Float, val top: Float, val right: Float, val bottom: Float) {
    /**
     * Where this lies in the camera's buffer. [matrix] is that of a SurfaceTexture. It would also turn the picture
     * upright and mirror it: only the PC turns, so nothing is taken from it but which part of the buffer is filled.
     */
    fun within(matrix: FloatArray): Cut {
        val (a, b) = matrix[12] to matrix[13]
        val across = listOf(a, a + matrix[0], a + matrix[4], a + matrix[0] + matrix[4])
        val down = listOf(b, b + matrix[1], b + matrix[5], b + matrix[1] + matrix[5])
        val (x, y) = across.min() to down.min()
        val (w, h) = across.max() - x to down.max() - y
        return Cut(x + left * w, y + top * h, x + right * w, y + bottom * h)
    }
}

/** The part of a whole 16:9 picture for [view]: the same as the camera's own, see [partOf]. */
fun cutOf(view: CameraView): Cut {
    val share = ZOOM_UNIT.toFloat() / view.zoom.coerceAtLeast(ZOOM_UNIT)
    fun start(place: Int) = (1 - share) * (1 + place.coerceIn(-1000, 1000) / 1000f) / 2
    val (x, y) = start(view.x) to start(view.y)
    return Cut(x, y, x + share, y + share)
}

/** For a window's corners, from the lower left one: where each is in the buffer, whose first line is the upper one. */
fun corners(cut: Cut) =
    floatArrayOf(cut.left, cut.bottom, cut.right, cut.bottom, cut.left, cut.top, cut.right, cut.top)

/**
 * A pixel made of several of the camera's is the middle of four places, so far from its own middle: with one
 * place alone fine lines would flicker. 0: one place is enough.
 */
fun tapsApart(cut: Cut, from: VideoSize, to: VideoSize): FloatArray {
    val one = (cut.right - cut.left) * from.width <= to.width * 1.01f
    return if (one) floatArrayOf(0f, 0f)
    else floatArrayOf((cut.right - cut.left) / to.width / 4, (cut.bottom - cut.top) / to.height / 4)
}

/**
 * When each picture was taken, by [System.nanoTime], as the sound has it too. Android lets a camera choose
 * (SENSOR_INFO_TIMESTAMP_SOURCE): that clock, or the one that also counts the hours of sleep; and what it draws for an
 * encoder should be by the first, whatever it chose. So this looks which of them it is. An encoder drops what is older
 * than its last one, so it never goes back.
 */
class Stamps {
    /** How far the camera's clock is behind. */
    private var behind = 0L
    private var last = 0L

    /** [taken]: the camera's own time of it. [boot]: [now] by the clock that counts sleep. All in nanoseconds. */
    fun of(taken: Long, now: Long, boot: Long): Long {
        fun fits(behind: Long) = now - taken - behind in 0..LATE
        // By neither: as if the quickest one until now had taken no time at all.
        if (!fits(behind)) behind = if (fits(0)) 0 else if (fits(now - boot)) now - boot else now - taken
        last = maxOf(taken + behind, last + 1)
        return last
    }

    private companion object {
        /** No picture takes so long until it is here. */
        const val LATE = 1_000_000_000L
    }
}

/**
 * The whole pictures that Tether can cut from, smallest first. Empty: the camera moves by itself, or has nothing of at
 * least 1080 lines. From fewer, a part of a third would have less than 430 pixels across.
 */
fun wholesOf(camera: CameraFacts): List<Pair<VideoSize, Double>> = if (camera.offCentre) emptyList() else {
    camera.sizes.filter { (size, rate) ->
        rate >= 29.5 && size.width * 9 == size.height * 16 && size.height >= 1080 && size.pixels <= VideoSize.STEPS.last().pixels
    }.distinct().sortedBy { it.first.pixels }
}

/**
 * The largest at so many pictures a second: the sensor has hardly more than 4K, so nothing is lost by cutting here.
 * A lens may do 60 without Android listing it for any size. Then the smallest: a move must not make it slower, and a
 * larger one that is listed for 30 only would.
 */
fun Lens.wholeFor(fps: Int): VideoSize = (wholes.lastOrNull { it.second >= fps - 0.5 } ?: wholes.first()).first

/** Not in the middle, on a lens that can only zoom there. */
fun Lens.cuts(view: CameraView) = wholes.isNotEmpty() && view.zoom > ZOOM_UNIT && (view.x != 0 || view.y != 0)

/** An [Eye] that can go over to another surface while it is open. */
interface SwitchEye : Eye {
    /** [done]: nothing is drawn on the one before any more. Not told if it fails or is closed. */
    fun switch(target: Surface, view: CameraView, done: () -> Unit)
}

/** Draws a part of the camera's whole picture for the encoder. The calls never wait. */
interface Cutter {
    /** Told on the camera's thread, and nothing after [stop]. */
    interface Events {
        /** The camera is to draw all of its picture on [whole]. */
        fun ready(whole: Surface)
        /** The first picture is with the encoder. */
        fun drew()
        fun failed(error: String)
    }

    /** [to] is taken only when there is something to draw: until then the camera may still draw on it. */
    fun start(from: VideoSize, to: Surface, view: CameraView)
    /** From the next picture on. */
    fun look(view: CameraView)
    /** Draws nothing more, and [then] the encoder is free for the camera. */
    fun letGo(then: () -> Unit)
    fun stop()
}

/**
 * The camera, with Tether cutting where it cannot. In the middle it is [camera] alone. With the first move out of it
 * the camera goes over to a [Cutter]'s surface, without being opened anew; a while after the picture is back in the
 * middle it goes back. Both ways show the same part, so that the picture stands still for a moment but does not jump.
 */
class CuttingEye(
    private val handler: Handler,
    private val events: Eye.Events,
    camera: (Eye.Events) -> SwitchEye,
    private val cutter: (Cutter.Events) -> Cutter,
    /** It does not work with this lens: that stays in the middle from now on. */
    private val refused: (Lens, String) -> Unit,
) : Eye {
    private enum class Way { Camera, Starting, Cutting, Leaving }

    private val camera = camera(object : Eye.Events {
        override fun opened() {
            opened = true
            if (way == Way.Starting && given) later(silent, SILENT_MS)
            events.opened()
        }

        override fun taken() = events.taken()
        override fun free() = events.free()

        override fun failed(error: String) {
            // A camera that is gone is no reason never to cut again.
            val gone = error.startsWith("ERROR_") || error == "CAMERA_DISCONNECTED"
            if (way == Way.Starting && given && opened && !gone) giveUp(error) else events.failed(error)
        }
    })

    private var way = Way.Camera
    private var lens: Lens? = null
    private var video: Video? = null
    private var view = CameraView()
    private var target: Surface? = null
    private var opened = false
    /** The camera was told to draw for the encoder itself. */
    private var asked = false
    private var cutting: Cutter? = null
    /** The camera was told to draw on the surface of [cutting]. */
    private var given = false
    /** The camera may still draw on this one. */
    private var last: Cutter? = null
    private val no = HashSet<String>()

    private class Asked(val turn: Int, val done: (Shot) -> Unit)

    /** A photo that waits for the change from one way to the other. */
    private var waiting: Asked? = null
    /** Meanwhile nothing else is asked of the camera: it would end the photo. */
    private var taking = false

    private val silent = Runnable { if (way == Way.Starting) giveUp("NO_CUT") }
    private val settled = Runnable { if (way == Way.Cutting) leave() }

    private fun later(what: Runnable, millis: Long) {
        handler.removeCallbacks(what)
        handler.postDelayed(what, millis)
    }

    private fun toCut(view: CameraView): Boolean {
        val lens = lens ?: return false
        return lens.id !in no && lens.cuts(view)
    }

    /** What the camera can do of it alone. */
    private fun own(view: CameraView) = if (lens?.wholes.isNullOrEmpty()) view else CameraView(view.zoom)

    override fun open(lens: Lens, video: Video, view: CameraView, target: Surface) {
        close()
        this.lens = lens
        this.video = video
        this.view = view
        this.target = target
        if (toCut(view)) begin() else openAlone()
    }

    private fun openAlone() {
        asked = true
        camera.open(lens ?: return, video ?: return, own(view), target ?: return)
    }

    override fun look(view: CameraView) {
        if (lens == null) return
        this.view = view
        if (taking) return cutting?.look(view) ?: Unit
        when (way) {
            Way.Camera -> if (toCut(view)) begin() else camera.look(own(view))
            Way.Starting, Way.Cutting -> {
                cutting?.look(view)
                settle()
            }
            // Looked at when the encoder is free.
            Way.Leaving -> Unit
        }
    }

    /** A drag that only comes through the middle must not change the way twice. */
    private fun settle() {
        if (toCut(view)) handler.removeCallbacks(settled)
        else if (way == Way.Cutting && !handler.hasCallbacks(settled)) handler.postDelayed(settled, SETTLED_MS)
    }

    private fun begin() {
        val (lens, target) = (lens ?: return) to (target ?: return)
        val video = video ?: return
        way = Way.Starting
        given = false
        lateinit var made: Cutter
        made = cutter(object : Cutter.Events {
            override fun ready(whole: Surface) {
                if (cutting !== made || way != Way.Starting) return
                given = true
                if (opened) {
                    later(silent, SILENT_MS)
                    camera.switch(whole, CameraView(), ::stopLast)
                } else {
                    camera.open(lens, video, CameraView(), whole)
                }
            }

            override fun drew() {
                if (cutting !== made || way != Way.Starting) return
                handler.removeCallbacks(silent)
                way = Way.Cutting
                settle()
                shoot()
            }

            override fun failed(error: String) {
                if (cutting === made && way != Way.Leaving) giveUp(error)
            }
        })
        cutting = made
        made.start(lens.wholeFor(video.fps), target, view)
    }

    private fun giveUp(error: String) {
        val lens = lens ?: return
        no += lens.id
        refused(lens, error)
        if (given) return leave()
        cutting?.stop()
        cutting = null
        way = Way.Camera
        if (asked) camera.look(own(view)) else openAlone()
        shoot()
    }

    private fun leave() {
        handler.removeCallbacks(silent)
        handler.removeCallbacks(settled)
        way = Way.Leaving
        val old = cutting ?: return
        old.letGo {
            if (cutting !== old) return@letGo
            stopLast()
            last = old
            cutting = null
            way = Way.Camera
            if (opened) {
                camera.switch(target ?: return@letGo, own(view), ::stopLast)
            } else {
                // Opened anew, which closes the one before.
                openAlone()
                stopLast()
            }
            // Moved again in the meantime.
            if (way == Way.Camera && toCut(view)) begin()
            shoot()
        }
    }

    override fun photo(turn: Int, drawn: VideoSize?, done: (Shot) -> Unit) {
        if (lens == null || taking || waiting != null) return done(Shot(null, "NO_CAMERA"))
        waiting = Asked(turn, done)
        shoot()
    }

    /** What is cut is taken whole: the camera zooms only into the middle. */
    private fun shoot() {
        if (way != Way.Camera && way != Way.Cutting) return
        val photo = waiting ?: return
        waiting = null
        taking = true
        handler.removeCallbacks(settled)
        val seen = view
        val cut = way == Way.Cutting
        val drawn = if (cut) lens?.wholeFor(video?.fps ?: RATE) else null
        camera.photo(if (cut) 0 else photo.turn, drawn) { shot ->
            taking = false
            // What was asked for in the meantime.
            if (lens != null && (way == Way.Cutting || view != seen)) look(view)
            photo.done(if (cut) Shot(shot.jpeg, shot.how, seen, photo.turn) else shot)
        }
    }

    private fun stopLast() {
        last?.stop()
        last = null
    }

    override fun close() {
        handler.removeCallbacks(silent)
        handler.removeCallbacks(settled)
        // So that the end of a photo changes nothing here any more.
        lens = null
        // First the camera: it must not draw on what is taken away.
        camera.close()
        cutting?.stop()
        cutting = null
        stopLast()
        way = Way.Camera
        target = null
        opened = false
        asked = false
        given = false
        waiting?.also { waiting = null }?.done?.invoke(Shot(null, "CLOSED"))
    }

    override fun watch(on: Boolean) = camera.watch(on)

    private companion object {
        /** So long in the middle before the camera does it alone again. */
        const val SETTLED_MS = 1_000L
        /** Shorter than the wait for a first picture in [CameraDesk]: there is still time for the other way. */
        const val SILENT_MS = 2_000L
    }
}
