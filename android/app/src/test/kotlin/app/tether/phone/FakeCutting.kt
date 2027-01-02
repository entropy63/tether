package app.tether.phone

import android.view.Surface
import app.tether.phone.camera.Cutter
import app.tether.phone.camera.Eye
import app.tether.phone.camera.Lens
import app.tether.phone.camera.Shot
import app.tether.phone.camera.SwitchEye
import app.tether.phone.camera.Video
import app.tether.phone.camera.VideoSize
import app.tether.phone.link.CameraView
import java.util.concurrent.CopyOnWriteArrayList

/** As a PC asks for it, as far as it matters here. */
fun at(fps: Int) = Video(VideoSize(1280, 720), fps, 4_000_000, steady = true)

/** A camera that notes on which surface it draws, and which part. Sessions are ready when the test says so. */
internal class FakeSwitchEye(val events: Eye.Events) : SwitchEye {
    sealed interface Did {
        data class Open(val target: Surface, val view: CameraView) : Did
        data class Switch(val target: Surface, val view: CameraView) : Did
        data class Look(val view: CameraView) : Did
        data class Photo(val turn: Int, val drawn: VideoSize?) : Did
        data object Close : Did
    }

    val did = CopyOnWriteArrayList<Did>()
    @Volatile var target: Surface? = null
    /** `false`: the test says itself when a session is ready, with [ready]. */
    @Volatile var atOnce = true
    @Volatile var opens = true
    /** Said in place of a session on another surface. */
    @Volatile var refuses: String? = null
    private var done: (() -> Unit)? = null

    override fun open(lens: Lens, video: Video, view: CameraView, target: Surface) {
        did += Did.Open(target, view)
        this.target = target
        if (opens) events.opened()
    }

    override fun switch(target: Surface, view: CameraView, done: () -> Unit) {
        did += Did.Switch(target, view)
        refuses?.let {
            refuses = null
            return events.failed(it)
        }
        this.done = { this.target = target; done() }
        if (atOnce) ready()
    }

    fun ready() {
        done?.also { done = null }?.invoke()
    }

    override fun look(view: CameraView) {
        did += Did.Look(view)
    }

    private var shot: ((Shot) -> Unit)? = null

    override fun photo(turn: Int, drawn: VideoSize?, done: (Shot) -> Unit) {
        did += Did.Photo(turn, drawn)
        shot = done
    }

    fun shoot(shot: Shot) = this.shot?.also { this.shot = null }?.invoke(shot)

    override fun close() {
        shoot(Shot(null, "CLOSED"))
        did += Did.Close
        target = null
        done = null
    }

    override fun watch(on: Boolean) = Unit
}

/** Every event comes when the test says so. */
internal class FakeCutter(val events: Cutter.Events, val whole: Surface) : Cutter {
    val views = CopyOnWriteArrayList<CameraView>()
    @Volatile var from: VideoSize? = null
    @Volatile var to: Surface? = null
    @Volatile var holds = false
    @Volatile var stopped = false
    @Volatile var letsGo: (() -> Unit)? = null

    override fun start(from: VideoSize, to: Surface, view: CameraView) {
        this.from = from
        this.to = to
        holds = true
        views += view
    }

    override fun look(view: CameraView) {
        views += view
    }

    override fun letGo(then: () -> Unit) {
        letsGo = {
            holds = false
            then()
        }
    }

    override fun stop() {
        stopped = true
        holds = false
    }
}
