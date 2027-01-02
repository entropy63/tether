package app.tether.phone.trial

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.BitmapFactory
import android.graphics.ImageFormat
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.hardware.camera2.params.StreamConfigurationMap
import android.media.ExifInterface
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import android.view.WindowManager
import android.widget.ScrollView
import android.widget.TextView
import app.tether.phone.camera.CameraEye
import app.tether.phone.camera.CuttingEye
import app.tether.phone.camera.Encoder
import app.tether.phone.camera.Eye
import app.tether.phone.camera.GlCutter
import app.tether.phone.camera.Heat
import app.tether.phone.camera.Lens
import app.tether.phone.camera.Shot
import app.tether.phone.camera.Video
import app.tether.phone.camera.VideoEncoder
import app.tether.phone.camera.VideoEncoders
import app.tether.phone.camera.VideoSize
import app.tether.phone.camera.androidLenses
import app.tether.phone.camera.finished
import app.tether.phone.camera.quarterTurns
import app.tether.phone.camera.videoFor
import app.tether.phone.link.CameraView
import java.io.File
import java.nio.ByteBuffer
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/**
 * Takes photos with the real camera classes and no PC, one for each lens and each kind of session, and writes what
 * came of it to `files/photos/table.txt` in its own folder. Never part of a Tether that is given out.
 */
class PhotoTrial : Activity() {
    private lateinit var text: TextView
    private var begun = false

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        text = TextView(this).apply {
            textSize = 12f
            setPadding(32, 160, 32, 96)
            setTextIsSelectable(true)
            text = "Photo test: it runs by itself, some 6 minutes. Hold the phone upright, at something bright with letters on it.\n\n"
        }
        setContentView(ScrollView(this).apply { addView(text) })
        if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) begin()
        else requestPermissions(arrayOf(Manifest.permission.CAMERA), 1)
    }

    override fun onRequestPermissionsResult(code: Int, names: Array<out String>, answers: IntArray) {
        super.onRequestPermissionsResult(code, names, answers)
        if (answers.firstOrNull() == PackageManager.PERMISSION_GRANTED) begin() else text.append("It needs the camera.")
    }

    private fun begin() {
        if (begun) return
        begun = true
        val folder = File(getExternalFilesDir(null) ?: filesDir, "photos").apply {
            deleteRecursively()
            mkdirs()
        }
        val table = File(folder, "table.txt")
        thread(name = "photo-trial") {
            Trial(applicationContext, folder) { line ->
                table.appendText(line + "\n")
                runOnUiThread { text.append(line + "\n") }
            }.run()
        }
    }
}

/** What is sent when the photo is taken. */
internal data class Case(val name: String, val lens: Lens, val video: Video, val view: CameraView)

internal fun casesOf(lens: Lens): List<Case> = buildList {
    fun add(name: String, height: Int, fps: Int, view: CameraView = CameraView()) {
        val size = VideoSize(height / 9 * 16, height)
        if (lens.fit(size) != size || (fps > 30 && !lens.holds(fps, size))) return
        add(Case(name, lens, videoFor(lens, size, fps, true, Int.MAX_VALUE, Heat.Fine), lens.within(view)))
    }
    add("1080-30", 1080, 30)
    add("1080-60", 1080, 60)
    add("4K-30", 2160, 30)
    if (lens.most >= 200) add("1080-30-zoom2", 1080, 30, CameraView(200))
    if (lens.movable && lens.most >= 200) {
        add("1080-30-moved", 1080, 30, CameraView(200, 600, 300))
        add("1080-60-moved", 1080, 60, CameraView(200, 600, 300))
    }
}

private class Trial(private val context: Context, private val folder: File, private val say: (String) -> Unit) {
    private val thread = HandlerThread("trial-camera").apply { start() }
    private val handler = Handler(thread.looper)

    fun run() {
        try {
            say("${Build.MODEL}, Android ${Build.VERSION.RELEASE}, ${Build.DISPLAY}")
            sizes()
            val lenses = androidLenses(context) { size, fps -> VideoEncoders.nameFor(size, fps) != null }.all
            if (lenses.isEmpty()) say("no camera")
            for (lens in lenses) say("lens ${lens.id}: ${lens.kind} ${lens.zoom}x, camera ${lens.camera} behind ${lens.behind}, cuts ${lens.wholes.isNotEmpty()}")
            say("\nnumber lens case | how | until the photo, still for (longest gap), pictures a second before and after | the photo")
            lenses.flatMap(::casesOf).forEachIndexed { n, case ->
                say("${n + 1} ${case.lens.id} ${case.name} | " + runCatching { one(n + 1, case) }.getOrElse { "broke: $it" })
                Thread.sleep(700)
            }
            say("\ndone")
        } finally {
            thread.quitSafely()
        }
    }

    private fun sizes() {
        val manager = context.getSystemService(CameraManager::class.java)
        fun top(all: Array<out android.util.Size>?) = all.orEmpty().sortedByDescending { it.width.toLong() * it.height }.take(3)
        fun of(id: String, name: String) = runCatching {
            val facts = manager.getCameraCharacteristics(id)
            val map: StreamConfigurationMap? = facts.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
            val most = facts.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP_MAXIMUM_RESOLUTION)
            say("camera $name: JPEG ${top(map?.getOutputSizes(ImageFormat.JPEG))}, slow ones " +
                "${top(map?.getHighResolutionOutputSizes(ImageFormat.JPEG))}, in a mode of its own ${top(most?.getOutputSizes(ImageFormat.JPEG))}, " +
                "level ${facts.get(CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL)}")
            facts.physicalCameraIds
        }.getOrElse { say("camera $name: $it"); emptySet() }
        for (id in runCatching { manager.cameraIdList.toList() }.getOrDefault(emptyList())) {
            for (behind in of(id, id)) of(behind, "$behind behind $id")
        }
    }

    private fun one(number: Int, case: Case): String {
        val pictures = CopyOnWriteArrayList<Long>()
        val trouble = CopyOnWriteArrayList<String>()
        fun now() = SystemClock.elapsedRealtime()
        lateinit var encoder: VideoEncoder
        lateinit var eye: CuttingEye
        fun there(what: () -> Unit) {
            val done = CountDownLatch(1)
            handler.post {
                runCatching(what).onFailure { trouble += it.toString() }
                done.countDown()
            }
            done.await(10, TimeUnit.SECONDS)
        }
        there {
            encoder = VideoEncoder(handler, object : Encoder.Events {
                override fun picture(key: Boolean, data: ByteBuffer, size: Int, time: Long) {
                    pictures += now()
                }
                override fun failed(error: String) {
                    trouble += "encoder $error"
                }
            })
            eye = CuttingEye(handler, object : Eye.Events {
                override fun opened() = Unit
                override fun taken() {
                    trouble += "in use"
                }
                override fun free() = Unit
                override fun failed(error: String) {
                    trouble += error
                }
            }, { CameraEye(context, handler, it) }, { GlCutter(handler, it) }, { _, error -> trouble += "does not cut: $error" })
            eye.open(case.lens, case.video, case.view, encoder.start(case.video))
        }
        try {
            Thread.sleep(3_500)
            if (pictures.isEmpty()) return "no video, $trouble"
            val asked = now()
            val before = pictures.count { it > asked - 1_000 }
            val taken = CountDownLatch(1)
            var shot: Shot? = null
            var after = 0L
            there {
                eye.photo(quarterTurns(case.lens.sensor, 0, case.lens.front)) {
                    shot = it
                    after = now() - asked
                    taken.countDown()
                }
            }
            if (!taken.await(15, TimeUnit.SECONDS)) return "no answer at all, $trouble"
            Thread.sleep(3_000)
            val end = now()
            val times = listOf(asked) + pictures.filter { it > asked } + end
            val still = times.zipWithNext { a, b -> b - a }.max()
            val then = pictures.count { it > end - 1_000 }
            val jpeg = shot!!.finished()
            val photo = if (jpeg == null) "NO PHOTO" else {
                val file = File(folder, "%02d-%s-%s.jpg".format(number, case.lens.kind.wire, case.name)).apply { writeBytes(jpeg) }
                val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                BitmapFactory.decodeByteArray(jpeg, 0, jpeg.size, bounds)
                val turn = ExifInterface(file.path).getAttributeInt(ExifInterface.TAG_ORIENTATION, 0)
                "${bounds.outWidth}x${bounds.outHeight}, ${jpeg.size / 1024} KB, orientation $turn, ${file.name}"
            }
            return "${shot.how} | $after ms, still $still ms, $before then $then | $photo" +
                if (trouble.isEmpty()) "" else " | TROUBLE $trouble"
        } finally {
            there {
                eye.close()
                encoder.stop()
            }
        }
    }
}
