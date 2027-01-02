package app.tether.phone.camera

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.ImageFormat
import android.graphics.Rect
import android.hardware.camera2.CameraAccessException
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureFailure
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.CaptureResult
import android.hardware.camera2.TotalCaptureResult
import android.hardware.camera2.params.OutputConfiguration
import android.hardware.camera2.params.SessionConfiguration
import android.media.ImageReader
import android.media.MediaCodec
import android.os.Build
import android.os.Handler
import android.util.Range
import android.view.Surface
import app.tether.phone.link.CameraView
import kotlin.math.abs

/** The camera itself. All of it on one thread, and its news too. */
interface Eye {
    interface Events {
        fun opened()
        /** Another app has it. */
        fun taken()
        /** After [watch]: no other app uses a camera any more. */
        fun free()
        /** [error]: Android's own name for it. */
        fun failed(error: String)
    }

    /** Closes what was open first. */
    fun open(lens: Lens, video: Video, view: CameraView, target: Surface)

    /** Another part of the picture from now on, while it runs or is still opening. */
    fun look(view: CameraView)

    /**
     * A photo of the part that is seen now, and after it the video goes on as before. [turn]: quarter turns to the
     * right that make it upright. [done] comes once, at the latest with [close]. Until the camera is open it waits.
     * [drawn]: the camera draws this size now, for Tether to cut from.
     */
    fun photo(turn: Int, drawn: VideoSize? = null, done: (Shot) -> Unit)
    fun close()
    fun watch(on: Boolean)
}

/**
 * Of the rates that reach [fps], the one that may also be slowest: more light in a dark room. [steady]: the one
 * that is never slower. Above 30 that is asked for also where Android does not list it, see [lensesOf].
 */
fun bestRange(ranges: List<Range<Int>>, fps: Int, steady: Boolean): Range<Int>? =
    Range(fps, fps).takeIf { steady && (fps > RATE || it in ranges) }
        ?: ranges.filter { it.upper == fps }.minByOrNull { it.lower }
        ?: ranges.minWithOrNull(compareBy({ abs(it.upper - fps) }, { it.lower }))

/** What the camera draws on besides the video, for a photo. */
class Sheet(val surface: Surface, val close: () -> Unit)

/** What only a real camera answers as it will: apart, so that the tests can answer otherwise. */
open class CameraDoors {
    open fun session(camera: CameraDevice, asked: SessionConfiguration) = camera.createCaptureSession(asked)

    /** Android's word on whether it would work. Many cameras have none, which is an exception. */
    open fun promises(camera: CameraDevice, asked: SessionConfiguration) = camera.isSessionConfigurationSupported(asked)

    open fun jpeg(size: VideoSize, handler: Handler, got: (ByteArray) -> Unit): Sheet {
        val reader = ImageReader.newInstance(size.width, size.height, ImageFormat.JPEG, 1)
        reader.setOnImageAvailableListener({
            // Closed in the meantime.
            runCatching { reader.acquireNextImage() }.getOrNull()?.use { image ->
                got(image.planes[0].buffer.let { from -> ByteArray(from.remaining()).also(from::get) })
            }
        }, handler)
        return Sheet(reader.surface, reader::close)
    }

    /** Nobody looks at it. It has to be taken away all the same, or the camera waits for room. */
    open fun unseen(size: VideoSize, handler: Handler): Sheet {
        val reader = ImageReader.newInstance(size.width, size.height, ImageFormat.YUV_420_888, 2)
        reader.setOnImageAvailableListener({ runCatching { reader.acquireLatestImage()?.close() } }, handler)
        return Sheet(reader.surface, reader::close)
    }
}

class CameraEye(
    context: Context,
    private val handler: Handler,
    private val events: Eye.Events,
    private val doors: CameraDoors = CameraDoors(),
) : SwitchEye {
    private val manager = context.getSystemService(CameraManager::class.java)
    /** Counts up with every [open] and [close]: news of an earlier camera is thrown away. */
    private var turn = 0
    private var device: CameraDevice? = null
    private var session: CameraCaptureSession? = null
    /** What is asked of every picture. It may be changed and asked again while the camera runs. */
    private var request: CaptureRequest.Builder? = null
    private var view = CameraView()
    private var lens: Lens? = null
    /** The pixels of the sensor behind [lens]. */
    private var sensor: Rect? = null
    /** Another session on the camera that is open, for this surface. */
    private var again: ((Surface) -> Unit)? = null
    /** Counts the sessions: only the last one that was asked for has a say. */
    private var round = 0
    private var switched: (() -> Unit)? = null
    private var video: Video? = null
    /** What the camera draws on for the video. */
    private var target: Surface? = null
    private var taking: Taking? = null
    /** Of photos that are done: the camera may still draw on them. */
    private val old = ArrayList<Sheet>()

    // Asked for before the service that holds the camera is started.
    @SuppressLint("MissingPermission")
    override fun open(lens: Lens, video: Video, view: CameraView, target: Surface) {
        close()
        this.lens = lens
        this.video = video
        this.view = view
        val mine = turn
        try {
            manager.openCamera(lens.camera, handler::post, object : CameraDevice.StateCallback() {
                override fun onOpened(camera: CameraDevice) {
                    if (mine != turn) return camera.close()
                    again = { start(camera, lens, video, it, mine) }
                    device = camera
                    events.opened()
                    trying(mine) { start(camera, lens, video, target, mine) }
                }

                override fun onDisconnected(camera: CameraDevice) {
                    camera.close()
                    if (mine != turn) return
                    endPhoto()
                    events.taken()
                }

                override fun onError(camera: CameraDevice, error: Int) {
                    camera.close()
                    if (mine != turn) return
                    endPhoto()
                    when (error) {
                        ERROR_CAMERA_IN_USE, ERROR_MAX_CAMERAS_IN_USE -> events.taken()
                        ERROR_CAMERA_DISABLED -> events.failed("ERROR_CAMERA_DISABLED")
                        ERROR_CAMERA_DEVICE -> events.failed("ERROR_CAMERA_DEVICE")
                        ERROR_CAMERA_SERVICE -> events.failed("ERROR_CAMERA_SERVICE")
                        else -> events.failed("ERROR_$error")
                    }
                }
            })
        } catch (e: CameraAccessException) {
            refused(e)
        } catch (e: SecurityException) {
            events.failed("SECURITY")
        } catch (e: IllegalArgumentException) {
            // This lens is not there any more.
            events.failed("NO_SUCH_CAMERA")
        }
    }

    private fun start(camera: CameraDevice, lens: Lens, video: Video, target: Surface, mine: Int) {
        this.target = target
        val facts = manager.getCameraCharacteristics(lens.camera)
        sensor = manager.getCameraCharacteristics(lens.behind ?: lens.camera)
            .get(CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE)
        val asked = ask(camera, lens, CameraDevice.TEMPLATE_RECORD)
        asked.apply {
            addTarget(target)
            facts.get(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES)
                ?.let { bestRange(it.toList(), video.fps, video.steady) }
                ?.let { set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, it) }
            val focus = facts.get(CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES) ?: intArrayOf()
            if (CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_VIDEO in focus) {
                set(CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_VIDEO)
            }
        }
        request = asked
        aim(asked)
        val now = ++round
        val told = object : CameraCaptureSession.StateCallback() {
            override fun onConfigured(made: CameraCaptureSession) {
                if (mine != turn || now != round) return
                session = made
                switched?.also { switched = null }?.invoke()
                trying(mine, ::ask)
                val photo = taking
                if (photo?.shot != null) endPhoto()
                else if (photo != null && session === made) step(photo) { prepare(photo) }
                clear()
            }

            override fun onConfigureFailed(made: CameraCaptureSession) {
                if (mine != turn || now != round) return
                endPhoto()
                events.failed(SESSION_REFUSED)
            }
        }
        doors.session(
            camera,
            SessionConfiguration(SessionConfiguration.SESSION_REGULAR, listOf(output(lens, target)), handler::post, told)
                .apply { sessionParameters = asked.build() },
        )
    }

    private fun output(lens: Lens, surface: Surface) = OutputConfiguration(surface).apply {
        // A photo too: without this it would be of another lens.
        lens.behind?.let(::setPhysicalCameraId)
        // Writing held up to the front camera is to be read by the others.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) mirrorMode = OutputConfiguration.MIRROR_MODE_NONE
    }

    private fun ask(camera: CameraDevice, lens: Lens, template: Int): CaptureRequest.Builder =
        if (lens.behind != null && lens.most > ZOOM_UNIT) camera.createCaptureRequest(template, setOf(lens.behind))
        else camera.createCaptureRequest(template)

    /**
     * One lens is zoomed by cutting its picture: the ratio of zoom could bring another lens, and is for the
     * middle only. All of a side together are zoomed by just that ratio.
     */
    private fun aim(request: CaptureRequest.Builder) {
        val lens = lens ?: return
        if (lens.kind == LensKind.Auto) {
            request.set(CaptureRequest.CONTROL_ZOOM_RATIO, view.zoom.toFloat() / ZOOM_UNIT)
            return
        }
        val sensor = sensor ?: return
        if (lens.most <= ZOOM_UNIT) return
        val part = partOf(sensor.width(), sensor.height(), view)
        val crop = Rect(part.left, part.top, part.left + part.width, part.top + part.height)
        if (lens.behind == null) request.set(CaptureRequest.SCALER_CROP_REGION, crop)
        else request.setPhysicalCameraKey(CaptureRequest.SCALER_CROP_REGION, crop, lens.behind)
    }

    /** Android keeps one repeating request, so a newer one takes the place of the last and nothing piles up. */
    override fun look(view: CameraView) {
        this.view = view
        val request = request ?: return
        trying(turn) {
            aim(request)
            ask()
        }
    }

    /** Android ends the session before, and with it the drawing on its surface, before the new one is ready. */
    override fun switch(target: Surface, view: CameraView, done: () -> Unit) {
        val again = again ?: return
        endPhoto()
        this.view = view
        session = null
        switched = done
        trying(turn) { again(target) }
    }

    private fun ask() {
        session?.setRepeatingRequest((request ?: return).build(), null, null)
    }

    /** The camera may go away between any two calls. */
    private fun trying(mine: Int, what: () -> Unit) {
        try {
            what()
        } catch (e: CameraAccessException) {
            if (mine != turn) return
            endPhoto()
            refused(e)
        } catch (e: RuntimeException) {
            if (mine != turn) return
            endPhoto()
            events.failed(e.javaClass.simpleName)
        }
    }

    private fun refused(e: CameraAccessException) = when (e.reason) {
        CameraAccessException.CAMERA_IN_USE, CameraAccessException.MAX_CAMERAS_IN_USE -> events.taken()
        CameraAccessException.CAMERA_DISABLED -> events.failed("CAMERA_DISABLED")
        CameraAccessException.CAMERA_DISCONNECTED -> events.failed("CAMERA_DISCONNECTED")
        else -> events.failed("CAMERA_ERROR")
    }

    /** A photo from when it is asked for until the camera draws for the video again. */
    private inner class Taking(val turn: Int, val drawn: VideoSize?, val done: (Shot) -> Unit) {
        val ways = ArrayDeque<PhotoWay>()
        /** `null`: the camera is not open yet, and nothing of it has begun. */
        var way: PhotoWay? = null
        var photo: Sheet? = null
        var small: Sheet? = null
        /** It is over, and the video is on its way back. */
        var shot: Shot? = null
        /** Takes it now, settled or not. Once for each way. */
        var shoot: Runnable? = null
        val late = Runnable { late(this) }
    }

    override fun photo(turn: Int, drawn: VideoSize?, done: (Shot) -> Unit) {
        if (lens == null || taking != null) return done(Shot(null, "NO_CAMERA"))
        val mine = Taking(turn, drawn, done)
        taking = mine
        handler.postDelayed(mine.late, PHOTO_MS)
        if (session != null) step(mine) { prepare(mine) }
    }

    /** What goes wrong here is the end of this way of taking it, not of the camera. */
    private fun step(mine: Taking, what: () -> Unit) {
        if (taking !== mine || mine.shot != null) return
        try {
            what()
        } catch (e: CameraAccessException) {
            back(mine, Shot(null, "CAMERA_ACCESS_${e.reason}"))
        } catch (e: RuntimeException) {
            otherWay(mine, e.javaClass.simpleName)
        }
    }

    private fun prepare(mine: Taking) {
        val (lens, video) = (lens ?: return) to (video ?: return)
        val map = manager.getCameraCharacteristics(lens.behind ?: lens.camera)
            .get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
        fun sizes(format: Int) = map?.getOutputSizes(format).orEmpty().map { VideoSize(it.width, it.height) }
        // The largest may be among those that are too slow for a row of them.
        val large = map?.getHighResolutionOutputSizes(ImageFormat.JPEG).orEmpty().map { VideoSize(it.width, it.height) }
        val size = photoSize(sizes(ImageFormat.JPEG) + large) ?: return back(mine, Shot(null, "NO_PHOTO_SIZE"))
        mine.photo = doors.jpeg(size, handler) { step(mine) { back(mine, Shot(it, "${mine.way?.word} $size")) } }
        mine.small = smallSize(sizes(ImageFormat.YUV_420_888))?.let { doors.unseen(it, handler) }
        mine.ways += photoWays(mine.drawn ?: video.size, video.fps, mine.drawn != null, lens.behind != null) { beside(mine) }
        begin(mine)
    }

    /** What Android says of video and photo together. Many say nothing. */
    private fun beside(mine: Taking): Boolean = runCatching {
        val outputs = listOfNotNull(target, mine.photo?.surface).map { output(lens!!, it) }
        val none = object : CameraCaptureSession.StateCallback() {
            override fun onConfigured(made: CameraCaptureSession) = Unit
            override fun onConfigureFailed(made: CameraCaptureSession) = Unit
        }
        val asked = SessionConfiguration(SessionConfiguration.SESSION_REGULAR, outputs, handler::post, none)
        request?.let { asked.sessionParameters = it.build() }
        doors.promises(device!!, asked)
    }.getOrDefault(false)

    private fun otherWay(mine: Taking, error: String) {
        mine.shoot?.let(handler::removeCallbacks)
        if (mine.ways.isEmpty()) back(mine, Shot(null, "${mine.way?.word} $error")) else step(mine) { begin(mine) }
    }

    private fun begin(mine: Taking) {
        val (camera, lens) = (device ?: return) to (lens ?: return)
        val way = mine.ways.removeFirst()
        mine.way = way
        val photo = mine.photo?.surface ?: return
        val shown = if (way == PhotoWay.Beside) target else mine.small?.surface
        val asked = if (way == PhotoWay.Beside) request else ask(camera, lens, CameraDevice.TEMPLATE_PREVIEW).also {
            shown?.let(it::addTarget)
            focus(it, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE)
            aim(it)
        }
        if (asked == null || shown == null) return otherWay(mine, "NO_SMALL_SIZE")
        session = null
        val now = ++round
        val told = object : CameraCaptureSession.StateCallback() {
            override fun onConfigured(made: CameraCaptureSession) {
                if (now == round) step(mine) { settle(mine, made, asked, photo) }
            }

            override fun onConfigureFailed(made: CameraCaptureSession) {
                if (now == round) step(mine) { otherWay(mine, SESSION_REFUSED) }
            }
        }
        doors.session(
            camera,
            SessionConfiguration(
                SessionConfiguration.SESSION_REGULAR, listOf(output(lens, shown), output(lens, photo)), handler::post, told,
            ).apply { sessionParameters = asked.build() },
        )
    }

    private fun focus(request: CaptureRequest.Builder, mode: Int) {
        val can = manager.getCameraCharacteristics((lens ?: return).camera)
            .get(CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES) ?: return
        if (mode in can) request.set(CaptureRequest.CONTROL_AF_MODE, mode)
    }

    /** A new session looks for light and focus anew, for a moment. */
    private fun settle(mine: Taking, made: CameraCaptureSession, asked: CaptureRequest.Builder, photo: Surface) {
        var seen = 0
        val shoot = object : Runnable {
            override fun run() {
                if (mine.shoot !== this) return
                mine.shoot = null
                step(mine) { shoot(mine, made, asked, photo) }
            }
        }
        mine.shoot = shoot
        handler.postDelayed(shoot, LIGHT_MS)
        made.setRepeatingRequest(asked.build(), object : CameraCaptureSession.CaptureCallback() {
            override fun onCaptureCompleted(of: CameraCaptureSession, request: CaptureRequest, now: TotalCaptureResult) {
                // The first ones may still say nothing.
                if (mine.shoot !== shoot || ++seen < 3) return
                if (!isSettled(now.get(CaptureResult.CONTROL_AE_STATE), now.get(CaptureResult.CONTROL_AF_STATE))) return
                handler.removeCallbacks(shoot)
                shoot.run()
            }
        }, handler)
    }

    private fun shoot(mine: Taking, made: CameraCaptureSession, asked: CaptureRequest.Builder, photo: Surface) {
        val still = ask(device ?: return, lens ?: return, CameraDevice.TEMPLATE_STILL_CAPTURE)
        still.addTarget(photo)
        // The same as before, or the lens would begin to look for its focus again.
        asked.get(CaptureRequest.CONTROL_AF_MODE)?.let { still.set(CaptureRequest.CONTROL_AF_MODE, it) }
        still.set(CaptureRequest.JPEG_ORIENTATION, mine.turn * 90)
        still.set(CaptureRequest.JPEG_QUALITY, PHOTO_QUALITY.toByte())
        aim(still)
        made.capture(still.build(), object : CameraCaptureSession.CaptureCallback() {
            override fun onCaptureFailed(of: CameraCaptureSession, request: CaptureRequest, failure: CaptureFailure) {
                step(mine) { otherWay(mine, "CAPTURE_FAILED") }
            }
        }, handler)
    }

    /** The session for the video again, whatever became of the photo. */
    private fun back(mine: Taking, shot: Shot) {
        mine.shot = shot
        mine.shoot?.let(handler::removeCallbacks)
        handler.removeCallbacks(mine.late)
        // Nothing was changed yet.
        if (mine.way == null) return endPhoto()
        handler.postDelayed(mine.late, BACK_MS)
        session = null
        trying(turn) { again?.invoke(target ?: return@trying) }
    }

    private fun late(mine: Taking) {
        if (taking !== mine) return
        if (mine.shot == null) return back(mine, Shot(null, "${mine.way?.word ?: "camera"} LATE"))
        endPhoto()
        events.failed("NO_SESSION")
    }

    private fun endPhoto() {
        val mine = taking ?: return
        taking = null
        handler.removeCallbacks(mine.late)
        mine.shoot?.let(handler::removeCallbacks)
        old += listOfNotNull(mine.photo, mine.small)
        mine.done(mine.shot ?: Shot(null, "CLOSED"))
    }

    override fun close() {
        endPhoto()
        turn++
        runCatching { session?.close() }
        session = null
        request = null
        again = null
        switched = null
        lens = null
        video = null
        target = null
        runCatching { device?.close() }
        device = null
        clear()
    }

    private fun clear() {
        old.forEach { it.close() }
        old.clear()
    }

    private var watching: CameraManager.AvailabilityCallback? = null
    private val freeNow = Runnable { if (watching != null) events.free() }

    override fun watch(on: Boolean) {
        if (on == (watching != null)) return
        handler.removeCallbacks(freeNow)
        watching?.let(manager::unregisterAvailabilityCallback)
        watching = null
        if (!on) return
        val used = HashSet<String>()
        val callback = object : CameraManager.AvailabilityCallback() {
            override fun onCameraAvailable(id: String) {
                used.remove(id)
                look()
            }

            override fun onCameraUnavailable(id: String) {
                used.add(id)
                look()
            }

            /** After a moment: two apps must not take it from each other again and again. */
            private fun look() {
                handler.removeCallbacks(freeNow)
                if (used.isEmpty()) handler.postDelayed(freeNow, SETTLED_MS)
            }
        }
        watching = callback
        manager.registerAvailabilityCallback(callback, handler)
    }

    private companion object {
        const val SETTLED_MS = 1_000L
        /** A photo has to be there after this, with all ways tried; then the video has to be back. */
        const val PHOTO_MS = 6_000L
        const val BACK_MS = 3_000L
        /** The most that is waited for exposure and focus. */
        const val LIGHT_MS = 1_000L
    }
}

/** Android has the camera open, but not as it was asked for. */
const val SESSION_REFUSED = "SESSION_REFUSED"

/** Asks Android for everything that [lensesOf] has to know. Takes a moment: once is enough, lenses do not change. */
fun androidLenses(context: Context, encodes: (VideoSize, Int) -> Boolean): Lenses {
    val manager = context.getSystemService(CameraManager::class.java)

    fun facts(id: String, whole: Boolean, cropsBehind: Boolean = false): CameraFacts? = runCatching {
        val said = manager.getCameraCharacteristics(id)
        val can = said.get(CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES) ?: intArrayOf()
        val several = CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES_LOGICAL_MULTI_CAMERA in can
        val sensor = said.get(CameraCharacteristics.SENSOR_INFO_PHYSICAL_SIZE)
        val map = said.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
        val ranges = said.get(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES).orEmpty()
        val fastest = ranges.maxOfOrNull { it.upper } ?: 0
        CameraFacts(
            id = id,
            facing = when (said.get(CameraCharacteristics.LENS_FACING)) {
                CameraCharacteristics.LENS_FACING_FRONT -> CameraFacts.Facing.Front
                CameraCharacteristics.LENS_FACING_BACK -> CameraFacts.Facing.Back
                else -> CameraFacts.Facing.Outside
            },
            ordinary = CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES_BACKWARD_COMPATIBLE in can,
            focal = said.get(CameraCharacteristics.LENS_INFO_AVAILABLE_FOCAL_LENGTHS)?.firstOrNull() ?: 0f,
            sensorWidth = sensor?.width ?: 0f,
            sensorHeight = sensor?.height ?: 0f,
            orientation = said.get(CameraCharacteristics.SENSOR_ORIENTATION) ?: 0,
            sizes = map?.getOutputSizes(MediaCodec::class.java).orEmpty().map { size ->
                // 0 is "not said", which only the plainest cameras do.
                val nanos = map!!.getOutputMinFrameDuration(ImageFormat.PRIVATE, size)
                VideoSize(size.width, size.height) to if (nanos <= 0) fastest.toDouble() else minOf(1e9 / nanos, fastest.toDouble())
            },
            mostCrop = said.get(CameraCharacteristics.SCALER_AVAILABLE_MAX_DIGITAL_ZOOM) ?: 1f,
            across = said.get(CameraCharacteristics.CONTROL_ZOOM_RATIO_RANGE)?.takeIf { several }?.let { it.lower..it.upper },
            cropsBehind = cropsBehind,
            offCentre = said.get(CameraCharacteristics.SCALER_CROPPING_TYPE) ==
                CameraCharacteristics.SCALER_CROPPING_TYPE_FREEFORM,
            behind = if (whole && several) {
                val crops = said.availablePhysicalCameraRequestKeys.orEmpty().any { it == CaptureRequest.SCALER_CROP_REGION }
                said.physicalCameraIds.mapNotNull { facts(it, whole = false, cropsBehind = crops) }
            } else {
                emptyList()
            },
            holds = ranges.filter { it.lower == it.upper }.map { it.upper },
            fast = map?.highSpeedVideoSizes.orEmpty()
                .filter { size -> map!!.getHighSpeedVideoFpsRangesFor(size).any { it.upper >= 60 } }
                .map { VideoSize(it.width, it.height) },
        )
    }.getOrNull()

    return lensesOf(runCatching { manager.cameraIdList.toList() }.getOrDefault(emptyList()).mapNotNull { facts(it, true) }, encodes)
}
