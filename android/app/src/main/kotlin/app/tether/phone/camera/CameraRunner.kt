package app.tether.phone.camera

import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import app.tether.phone.link.Answer
import app.tether.phone.link.CameraCall
import app.tether.phone.link.CameraInfo
import app.tether.phone.link.CameraView
import app.tether.phone.link.LinkCode
import app.tether.phone.link.PhotoAsk
import app.tether.phone.link.PhotoNo
import java.nio.ByteBuffer
import java.util.concurrent.Executor
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread

/** The device around the camera, as far as sending needs it. */
interface CameraBody {
    interface Events {
        /** Held another way: 0, 90, 180 or 270 degrees from its natural one. */
        fun turned(quarter: Int)
        fun heat(now: Heat)
    }

    /** Awake, and Wi-Fi without its power saving; and [Events.turned]. */
    fun awake(on: Boolean)
    fun feelHeat(on: Boolean)
    fun heat(): Heat
    fun quarter(): Int
    fun locked(): Boolean
    /** Once: the signs that the person has chosen. */
    fun sign()
}

/** What the person and the rest of the app see of it. */
data class CameraState(
    val notice: Notice = Notice.None,
    val heat: Heat = Heat.Fine,
    /** What is made, when heat has changed it. */
    val video: Video? = null,
    /** The microphone is on too, and the PC gets what it hears. */
    val sound: Boolean = false,
) {
    /** The camera is on, or about to be. */
    val on get() = notice == Notice.On || notice == Notice.Reconnecting
}

/**
 * Carries out what [CameraDesk] says. It is there only while the switch is on, with one thread that
 * sleeps while nothing happens. Every public function may be called from any thread and never waits.
 */
class CameraRunner(
    private val port: CameraPort,
    private val desk: CameraDesk,
    private val record: CameraRecord,
    eye: (Handler, Eye.Events) -> Eye,
    encoder: (Handler, Encoder.Events) -> Encoder,
    body: (Handler, CameraBody.Events) -> CameraBody,
    private val show: (CameraState) -> Unit,
    private val forget: (Long) -> Unit,
    /** The lens of this name does not do 60. */
    private val cannotHold: (String) -> Unit,
    private val looper: Looper = HandlerThread("tether-camera").apply { start() }.looper,
    private val clock: () -> Long = SystemClock::elapsedRealtime,
    /** What blocks, one after the other: the PC must not hear an old "no" after a new call. */
    private val aside: Executor = ThreadPoolExecutor(1, 1, 5, TimeUnit.SECONDS, LinkedBlockingQueue()) {
        Thread(it, "tether-camera-dial").apply { isDaemon = true }
    }.apply { allowCoreThreadTimeOut(true) },
    /** Blocks. */
    private val finish: (Shot) -> ByteArray? = Shot::finished,
    /** The person lets recordings have the sound of this phone, and Android does too. */
    private val mayHear: () -> Boolean = { false },
    private val microphone: (Microphone.Events) -> Microphone,
) {
    private val handler = Handler(looper)
    private val eye = eye(handler, object : Eye.Events {
        override fun opened() = act { desk.cameraOpened(it) }
        override fun taken() = act { desk.taken() }
        override fun free() = act { desk.free(it) }
        override fun failed(error: String) = act { desk.failed(error, it) }
    })
    private val encoder = encoder(handler, object : Encoder.Events {
        override fun picture(key: Boolean, data: ByteBuffer, size: Int, time: Long) =
            this@CameraRunner.picture(key, data, size, time)
        override fun failed(error: String) = act { desk.failed(error, it) }
    })
    private val body: CameraBody = body(handler, object : CameraBody.Events {
        override fun turned(quarter: Int) {
            handler.post { look() }
        }

        override fun heat(now: Heat) = this@CameraRunner.post { desk.heat(now, it) }
    })

    /** The side that was last opened; `null`: none yet. */
    @Volatile var front: Boolean? = null
        private set

    // From here on only on the handler's thread.
    private var sender: CameraSender? = null
        set(value) {
            field = value
            wantsSound = false
            listen()
        }
    /** The PC does, over the connection of [sender]. */
    private var wantsSound = false
    private var mic: Microphone? = null
    private var hears = false
    private var shown = CameraState()
    /** Counts up: an answer to an older try is thrown away. */
    private var dial = 0
    private var call = 0L
    private var calledAt = 0L
    private var open = false
    private var lens: Lens? = null
        set(value) {
            field = value
            front = value?.front
        }
    private var heat = Heat.Fine
    private var fps = 30
    private var gavePicture = false
    /** Only until it is known, and only at 60. */
    private var check: RateCheck? = null
    /** Tether cuts the part out: what comes then says nothing of the camera alone, and a switch takes a moment. */
    private var cut = false
    private var paused = false
    private var lastLook: Look? = null
    /** The photo that is being taken or is on its way to the PC. One at a time. */
    private var photo: PhotoAsk? = null
    /** It waits for the first picture, as after another lens. */
    private var photoWaits = false
    /** The camera is at it: what comes of the video meanwhile says nothing of the camera. */
    private var taking = false
    private var gone = false
    private val happened = ArrayDeque<(Long) -> List<Do>>()
    private var acting = false
    private val tick = Runnable { act { desk.tick(it) } }

    fun started() = post { desk.started(it) }
    fun lost() = post { desk.lost() }
    fun called(new: CameraCall) = post {
        if (new.call != 0L && new.call != call) {
            call = new.call
            calledAt = it
        }
        desk.called(new, body.locked(), body.heat(), it)
    }
    fun stopPressed() = post { desk.stopPressed() }
    /** [mayHear] may say another thing now. */
    fun soundChanged() {
        handler.post { if (!gone) listen() }
    }

    /** The switch is off. Nothing of it is left after this. */
    fun off() {
        handler.post {
            act { desk.switchedOff() }
            gone = true
            handler.removeCallbacksAndMessages(null)
            if (looper !== Looper.getMainLooper()) looper.quitSafely()
        }
    }

    private fun post(what: (Long) -> List<Do>) {
        handler.post { act(what) }
    }

    /** [what] happened now; and then everything that follows from it. What happens meanwhile comes after that. */
    private fun act(what: (Long) -> List<Do>) {
        happened.add(what)
        if (acting) return
        acting = true
        try {
            while (!gone) follow(happened.removeFirstOrNull() ?: break)
        } finally {
            acting = false
        }
    }

    private fun follow(what: (Long) -> List<Do>) {
        val orders = ArrayDeque(what(clock()))
        while (orders.isNotEmpty()) {
            val order = orders.removeFirst()
            val error = runCatching { carryOut(order) }.exceptionOrNull() ?: continue
            // What was still to be done belongs to a camera that is there.
            orders.clear()
            orders.addAll(desk.failed(errorName(error), clock()))
        }
    }

    private fun carryOut(order: Do) {
        when (order) {
            is Do.OpenCamera -> openCamera(order.lens, order.video, order.view)
            is Do.Look -> {
                cut = lens?.cuts(order.view) == true
                eye.look(order.view)
            }
            Do.CloseCamera -> closeCamera()
            is Do.Connect -> connect(order.call)
            is Do.Disconnect -> {
                dial++
                val old = sender ?: return
                sender = null
                if (order.why == null) old.cut() else old.end(order.why)
            }
            is Do.SayNo -> aside.execute { runCatching { port.sayNo(order.call, order.why) } }
            Do.Sign -> body.sign()
            is Do.Warm -> {
                heat = order.heat
                check?.again()
                look()
            }
            is Do.Show -> {
                eye.watch(order.notice == Notice.Busy)
                body.feelHeat(open || order.notice == Notice.Hot)
                shown = CameraState(order.notice, order.heat, order.video, hears)
                show(shown)
            }
            is Do.Wake -> {
                handler.removeCallbacks(tick)
                order.millis?.let { handler.postDelayed(tick, it) }
            }
            is Do.Forget -> forget(order.call)
            is Do.CannotHold -> cannotHold(order.lens)
            is Do.Note -> record.add(call, clock() - calledAt, order.what, order.error)
        }
    }

    private fun openCamera(lens: Lens, video: Video, view: CameraView) {
        // The old one first: it must not draw on what is taken away.
        eye.close()
        if (!open) {
            open = true
            heat = body.heat()
            body.awake(true)
            body.feelHeat(true)
        }
        this.lens = lens
        fps = video.fps
        gavePicture = false
        check = if (fps > RATE) RateCheck() else null
        cut = lens.cuts(view)
        paused = false
        sender?.anew(fps)
        // Said anew with every lens, also when it is the same: the PC waits for it.
        lastLook = null
        look()
        eye.open(lens, video, view, encoder.start(video))
    }

    private fun closeCamera() {
        if (!open) return
        open = false
        lastLook = null
        if (photoWaits) noPhoto(PhotoNo.Failed)
        try {
            runCatching { eye.close() }
            runCatching { encoder.stop() }
        } finally {
            body.awake(false)
            body.feelHeat(false)
        }
    }

    private fun connect(call: Long) {
        val mine = ++dial
        aside.execute {
            val answer = runCatching { port.open(call) }.getOrDefault(Answer.Error(LinkCode.Unreachable))
            handler.post {
                if (mine != dial || gone) {
                    (answer as? Answer.Ok)?.value?.cut()
                    return@post
                }
                when (answer) {
                    is Answer.Ok -> {
                        connected(answer.value)
                        act { desk.connected(answer.value.info, it) }
                    }
                    is Answer.Error -> act { desk.cut(answer.code, it) }
                }
            }
        }
    }

    private fun connected(line: CameraLine) {
        val now = lookNow() ?: return line.cut()
        lastLook = now
        lateinit var mine: CameraSender
        fun ifMine(what: () -> Unit) {
            handler.post { if (sender === mine) what() }
        }
        mine = CameraSender(line, now, fps, object : CameraSender.Events {
            override fun room() = ifMine {
                if (paused) encoder.pause(false)
                paused = false
                encoder.wantKey()
            }

            override fun wantKey() = ifMine { encoder.wantKey() }
            private val wanted = AtomicReference<CameraInfo?>()

            override fun photo(ask: PhotoAsk) = ifMine { this@CameraRunner.photo(ask) }

            /** Only the newest counts, also when the camera takes its time with an older one. */
            override fun use(info: CameraInfo) {
                if (wanted.getAndSet(info) != null) return
                handler.post {
                    val newest = wanted.getAndSet(null) ?: return@post
                    if (sender !== mine) return@post
                    act { desk.use(newest, it) }
                    wantSound(newest.sound)
                }
            }

            override fun over() = ifMine {
                sender = null
                act { desk.over() }
            }

            override fun lost() = ifMine {
                sender = null
                act { desk.cut(null, it) }
            }
        })
        sender = mine
        encoder.wantKey()
        wantSound(line.info.sound)
    }

    private fun wantSound(wanted: Boolean) {
        if (wanted == wantsSound || sender == null) return
        wantsSound = wanted
        listen()
    }

    /** The microphone is on exactly while the PC wants it and may have it. Nothing of this touches the video. */
    private fun listen() {
        val to = sender?.takeIf { wantsSound }
        if (to != null && mayHear()) {
            if (mic == null) mic = hear(to)
            return
        }
        mic?.stop()
        mic = null
        hears(false, "")
        to?.noSound(nowUs())
    }

    private fun hear(to: CameraSender): Microphone {
        lateinit var mine: Microphone
        mine = microphone(object : Microphone.Events {
            override fun sound(data: ByteBuffer, size: Int, time: Long) = to.sound(data, size, time)

            override fun hears(on: Boolean, why: String) {
                if (!on) to.noSound(nowUs())
                handler.post { if (mic === mine) this@CameraRunner.hears(on, why) }
            }
        })
        return mine
    }

    private fun nowUs() = System.nanoTime() / 1_000

    private fun hears(on: Boolean, why: String) {
        if (on != hears) {
            hears = on
            shown = shown.copy(sound = on)
            if (shown.on) show(shown)
        } else if (why.isEmpty()) {
            return
        }
        act { listOf(Do.Note(if (on) "sound" else "no sound", why)) }
    }

    private fun photo(ask: PhotoAsk) {
        val no = if (photo != null) PhotoNo.Busy else if (!open || ask.call != call) PhotoNo.Failed else null
        if (no != null) {
            sender?.noPhoto(ask.photo, no)
            return
        }
        photo = ask
        photoWaits = true
        act { listOf(Do.Note("photo asked")) }
        if (gavePicture) take()
    }

    private fun take() {
        val ask = photo?.takeIf { photoWaits } ?: return
        photoWaits = false
        taking = true
        try {
            eye.photo(lookNow()?.turn ?: 0) { taken(ask, it) }
        } catch (e: RuntimeException) {
            taken(ask, Shot(null, errorName(e)))
        }
    }

    private fun taken(ask: PhotoAsk, shot: Shot) {
        if (photo !== ask || !taking) return
        taking = false
        check?.again()
        // The camera draws for the video anew, and that has to be seen.
        gavePicture = false
        act { listOf(Do.Note("photo", shot.how)) + desk.photoOver(it) }
        if (shot.jpeg == null) return noPhoto(PhotoNo.Failed)
        thread(name = "tether-camera-photo", isDaemon = true) {
            // Whatever there is no memory for is no photo.
            val jpeg = runCatching { finish(shot) }.getOrNull()
            val no = when {
                jpeg == null -> PhotoNo.Failed
                runCatching { port.photo(ask, jpeg) }.getOrDefault(false) -> null
                else -> PhotoNo.Lost
            }
            handler.post { if (photo === ask) noPhoto(no) }
        }
    }

    /** It is over. [why] `null`: the PC knows. */
    private fun noPhoto(why: PhotoNo?) {
        val ask = photo ?: return
        photo = null
        photoWaits = false
        act { listOf(Do.Note("photo over", why?.name.orEmpty())) }
        if (why != null) sender?.noPhoto(ask.photo, why)
    }

    private fun picture(key: Boolean, data: ByteBuffer, size: Int, time: Long) {
        val room = sender?.picture(key, data, size, time) ?: true
        if (!gavePicture) {
            gavePicture = true
            act { desk.firstPicture(it) }
            take()
        }
        if (!room && !paused && open) {
            // No use in making what cannot be sent.
            paused = true
            encoder.pause(true)
        }
        if (paused || cut || taking) {
            check?.again()
        } else {
            val enough = check?.picture(clock()) ?: return
            check = null
            if (!enough) act { desk.tooSlow(it) }
        }
    }

    private fun lookNow() = lens?.let { Look(quarterTurns(it.sensor, body.quarter(), it.front), it.front, heat) }

    private fun look() {
        val now = lookNow()?.takeIf { it != lastLook && open } ?: return
        lastLook = now
        sender?.look(now)
    }
}
