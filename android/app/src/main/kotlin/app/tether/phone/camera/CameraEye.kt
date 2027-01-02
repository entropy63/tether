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
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.params.OutputConfiguration
import android.hardware.camera2.params.SessionConfiguration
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

class CameraEye(context: Context, private val handler: Handler, private val events: Eye.Events) : SwitchEye {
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

    // Asked for before the service that holds the camera is started.
    @SuppressLint("MissingPermission")
    override fun open(lens: Lens, video: Video, view: CameraView, target: Surface) {
        close()
        this.lens = lens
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
                    if (mine == turn) events.taken()
                }

                override fun onError(camera: CameraDevice, error: Int) {
                    camera.close()
                    if (mine != turn) return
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
        val output = OutputConfiguration(target)
        lens.behind?.let(output::setPhysicalCameraId)
        // Writing held up to the front camera is to be read by the others.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            output.mirrorMode = OutputConfiguration.MIRROR_MODE_NONE
        }
        val facts = manager.getCameraCharacteristics(lens.camera)
        sensor = manager.getCameraCharacteristics(lens.behind ?: lens.camera)
            .get(CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE)
        val asked = if (lens.behind != null && lens.most > ZOOM_UNIT) {
            camera.createCaptureRequest(CameraDevice.TEMPLATE_RECORD, setOf(lens.behind))
        } else {
            camera.createCaptureRequest(CameraDevice.TEMPLATE_RECORD)
        }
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
            }

            override fun onConfigureFailed(made: CameraCaptureSession) {
                if (mine == turn && now == round) events.failed(SESSION_REFUSED)
            }
        }
        camera.createCaptureSession(
            SessionConfiguration(SessionConfiguration.SESSION_REGULAR, listOf(output), handler::post, told)
                .apply { sessionParameters = asked.build() },
        )
    }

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
            if (mine == turn) refused(e)
        } catch (e: RuntimeException) {
            if (mine == turn) events.failed(e.javaClass.simpleName)
        }
    }

    private fun refused(e: CameraAccessException) = when (e.reason) {
        CameraAccessException.CAMERA_IN_USE, CameraAccessException.MAX_CAMERAS_IN_USE -> events.taken()
        CameraAccessException.CAMERA_DISABLED -> events.failed("CAMERA_DISABLED")
        CameraAccessException.CAMERA_DISCONNECTED -> events.failed("CAMERA_DISCONNECTED")
        else -> events.failed("CAMERA_ERROR")
    }

    override fun close() {
        turn++
        runCatching { session?.close() }
        session = null
        request = null
        again = null
        switched = null
        lens = null
        runCatching { device?.close() }
        device = null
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
