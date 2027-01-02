package app.tether.phone.camera

import app.tether.phone.link.CameraCall
import app.tether.phone.link.CameraInfo
import app.tether.phone.link.CameraNo
import app.tether.phone.link.CameraView
import app.tether.phone.link.LinkCode

/** What [CameraRunner] has to do, in this order. */
sealed interface Do {
    /** Have this lens open and make this video of it, whatever there is now. */
    data class OpenCamera(val lens: Lens, val video: Video, val view: CameraView = CameraView()) : Do
    /** Another part of the picture, of the camera that is open or about to be. */
    data class Look(val view: CameraView) : Do
    data object CloseCamera : Do
    data class Connect(val call: Long) : Do
    /** End the connection or the try to make one. With a reason the PC is told it first. */
    data class Disconnect(val why: CameraNo?) : Do
    /** For a call without a connection. */
    data class SayNo(val call: Long, val why: CameraNo) : Do
    /** The camera is open now: the signs that the person has chosen, once for a call. */
    data object Sign : Do
    /** The PC is told how warm the phone is. */
    data class Warm(val heat: Heat) : Do
    /** [video]: what is made now, to say what heat has made of it. */
    data class Show(val notice: Notice, val heat: Heat = Heat.Fine, val video: Video? = null) : Do
    /** One [CameraDesk.tick] after so long, in place of an earlier one; `null`: none. */
    data class Wake(val millis: Long?) : Do
    /** This lens does not do 60: keep that, and tell the PC. */
    data class CannotHold(val lens: String) : Do
    /** The PC is to offer this call once more, when it can be reached. */
    data class Forget(val call: Long) : Do
    data class Note(val what: String, val error: String = "") : Do
}

enum class Notice {
    None, Ready, On, Reconnecting, Stopped, Busy, Hot,
    /** The PC wants the camera, and the person has to tap. */
    Tap,
    /** Nobody wants it now, but Android gives no camera before the person has tapped. */
    Again,
}

/** Kept over a restart of the app. */
interface CameraMemory {
    /** The call for which Stop was pressed. */
    var stopped: Long
}

/**
 * The rules of the phone as the PC's camera: what happens comes in, with the time, and what is to
 * be done goes out. It touches nothing itself. It is there only while the switch is on.
 */
class CameraDesk(
    private val lenses: () -> Lenses,
    private val askFirst: () -> Boolean,
    private val memory: CameraMemory,
) {
    private enum class At { Waiting, Opening, Live, Stopped, Busy, Hot, Tap }

    private var at = At.Waiting
    private var right = false
    private var call: CameraCall? = null
    private var last = 0L
    /** The name of the lens that the PC wants, and the one it gets: that one, or what is there in its place. */
    private var asked: String? = null
    private var lens: Lens? = null
    private var info: CameraInfo? = null
    private var heat = Heat.Fine
    /** What the camera was last told to make, and with which lens. */
    private var made: Lens? = null
    private var view = CameraView()
    private var video: Video? = null
    private var eye = false
    /** Lenses that did not come up to 60 in this call. */
    private val slow = HashSet<String>()
    /** Since when there are pictures; `null`: the lens that was last opened has given none yet. */
    private var pictureAt: Long? = null
    /** They are waited for only because of a photo: that says nothing of the lens. */
    private var afterPhoto = false
    private var askedAt = 0L
    private var tries = 0
    /** Since when there is a connection, or since when there is none, and when to try again. */
    private var lineAt: Long? = null
    private var cutAt: Long? = null
    private var redialAt: Long? = null
    private var dials = 0
    private var wasCut = false
    /** The person has not been shown yet that the camera is on. */
    private var unsigned = false
    private var shown: Do.Show? = null

    private val busy get() = at == At.Opening || at == At.Live

    /** The service runs and was started from the screen: Android lets it have the camera. */
    fun started(now: Long): List<Do> {
        right = true
        return when (at) {
            At.Tap -> {
                tries = 0
                open(now)
            }
            At.Waiting -> show(Notice.Ready)
            else -> emptyList()
        }
    }

    /** The service is gone, or Android would not let it start. */
    fun lost(): List<Do> {
        right = false
        return when {
            busy -> end(CameraNo.Touch, At.Tap, Notice.Tap, "service gone")
            at == At.Waiting -> idle()
            else -> emptyList()
        }
    }

    fun switchedOff(): List<Do> {
        val out = leave(CameraNo.Off)
        at = At.Waiting
        call = null
        right = false
        return out + show(Notice.None) + Do.Wake(null)
    }

    /** [locked]: the phone is. [heat]: as it is now, since nobody listens for it while the camera is off. */
    fun called(new: CameraCall, locked: Boolean, heat: Heat, now: Long): List<Do> {
        if (new.call == 0L) return over()
        if (new.call == call?.call) return emptyList()
        val before = leave(null)
        // The same one again: it was given up when home was gone, and now that is back.
        val again = new.call == last
        last = new.call
        call = new
        info = null
        tries = 0
        dials = 0
        wasCut = false
        this.heat = heat
        if (!again) slow.clear()
        if (!again || new.lens != asked) {
            asked = new.lens
            lens = null
        }
        unsigned = !again
        return before + when {
            new.call == memory.stopped -> refuse(new, CameraNo.Stopped, At.Stopped, Notice.Stopped)
            !right || (locked && askFirst()) -> refuse(new, CameraNo.Touch, At.Tap, Notice.Tap)
            heat == Heat.Critical -> refuse(new, CameraNo.TooHot, At.Hot, Notice.Hot)
            else -> open(now)
        }
    }

    private fun refuse(call: CameraCall, why: CameraNo, to: At, notice: Notice): List<Do> {
        at = to
        // It goes on only when the person has tapped, or waited for it.
        unsigned = false
        // Another call asks anew, also when the notice of the last one was swiped away.
        shown = null
        return listOf(Do.Note("no", why.wire), Do.SayNo(call.call, why)) + show(notice) + Do.Wake(null)
    }

    private fun open(now: Long): List<Do> {
        val call = call ?: return over()
        val lens = lens ?: lenses().pick(asked)
            ?: return end(CameraNo.Failed, At.Tap, Notice.Tap, "gave up", "NO_CAMERA")
        at = At.Opening
        // A connection that is there, or is being made, is used again.
        val connect = if (lineAt != null || cutAt != null) emptyList() else {
            cutAt = now
            listOf(Do.Connect(call.call))
        }
        return listOf(Do.Note("open")) + camera(lens, now) + connect + notice() + wake(now)
    }

    /** From here on the first picture is waited for again. */
    private fun camera(lens: Lens, now: Long): Do {
        this.lens = lens
        val wanted = wanted(lens)
        video = wanted
        made = lens
        view = lens.within(info?.view ?: CameraView())
        eye = false
        pictureAt = null
        afterPhoto = false
        askedAt = now
        return Do.OpenCamera(lens, wanted, view)
    }

    private fun wanted(lens: Lens): Video {
        val info = info
        val most = if (lens.id in slow) RATE else Int.MAX_VALUE
        if (info != null) {
            val fps = minOf(info.fps, most)
            return videoFor(lens, VideoSize(info.width, info.height), fps, info.steady, info.bitrate, heat)
        }
        val call = call!!
        return videoFor(lens, VideoSize(call.width, call.height), minOf(call.fps, most), call.steady, Int.MAX_VALUE, heat)
    }

    private fun wants(new: CameraInfo) {
        info = new
        if (new.lens == asked) return
        asked = new.lens
        lens = lenses().pick(new.lens) ?: lens
        tries = 0
    }

    /** Another lens, size or rate, or only another part of the picture, if that follows from what is known now. */
    private fun change(now: Long): List<Do> {
        val lens = lens ?: return emptyList()
        if (lens != made || wanted(lens) != video) return listOf(camera(lens, now))
        val seen = lens.within(info?.view ?: CameraView())
        if (seen == view) return emptyList()
        view = seen
        return listOf(Do.Look(seen))
    }

    fun cameraOpened(now: Long): List<Do> = ifBusy {
        eye = true
        askedAt = now
        val sign = if (unsigned) listOf(Do.Sign) else emptyList()
        unsigned = false
        listOf(Do.Note("opened")) + sign + wake(now)
    }

    fun firstPicture(now: Long): List<Do> = ifBusy {
        pictureAt = now
        afterPhoto = false
        listOf(Do.Note("picture")) + settle(now)
    }

    /** For a photo the camera was made to draw for the video anew, and must not stay without a picture. */
    fun photoOver(now: Long): List<Do> = ifBusy {
        val since = pictureAt ?: return@ifBusy emptyList()
        if (now - since >= STEADY_MS) tries = 0
        pictureAt = null
        afterPhoto = true
        askedAt = now
        listOf(wake(now))
    }

    fun connected(info: CameraInfo, now: Long): List<Do> {
        if (!busy) return listOf(Do.Disconnect(null))
        wants(info)
        lineAt = now
        cutAt = null
        redialAt = null
        return listOf(Do.Note("connected")) + change(now) + settle(now)
    }

    private fun settle(now: Long): List<Do> {
        if (pictureAt != null && lineAt != null) at = At.Live
        return notice() + wake(now)
    }

    /** The connection ended, or could not be made. [code] `null`: it was simply lost. */
    fun cut(code: LinkCode?, now: Long): List<Do> = ifBusy {
        when (code) {
            LinkCode.CameraGone, LinkCode.CameraOff, LinkCode.CameraTaken, LinkCode.CameraHome, LinkCode.NotPaired -> {
                // Nothing is there any more that could be told.
                lineAt = null
                listOf(Do.Note("cut", code.wire)) + over()
            }
            else -> {
                // One that is lost again and again at once is made ever more slowly.
                if (lineAt?.let { now - it >= STEADY_MS } == true) dials = 0
                lineAt = null
                wasCut = true
                if (cutAt == null) cutAt = now
                redialAt = now + REDIAL_MS[dials.coerceAtMost(REDIAL_MS.lastIndex)]
                dials++
                listOf(Do.Note("cut", code?.wire.orEmpty())) + notice() + wake(now)
            }
        }
    }

    /** Another app has the camera. */
    fun taken(): List<Do> = ifBusy { end(CameraNo.InUse, At.Busy, Notice.Busy, "in use") }

    fun free(now: Long): List<Do> = if (at == At.Busy) open(now) else emptyList()

    /** At 60 a second clearly fewer came. */
    fun tooSlow(now: Long): List<Do> = ifBusy { slower("too slow", "", learn = true, now) ?: emptyList() }

    /**
     * From 60 to 30 in the same call. `null`: 60 is not what it makes. A hot phone slows down by itself, so nothing
     * is learnt then.
     */
    private fun slower(what: String, error: String, learn: Boolean, now: Long): List<Do>? {
        val lens = lens?.takeIf { (video?.fps ?: 0) > RATE } ?: return null
        slow.add(lens.id)
        val kept = if (learn && heat == Heat.Fine) listOf(Do.CannotHold(lens.id)) else emptyList()
        return listOf(Do.Note(what, error)) + change(now) + kept + notice() + wake(now)
    }

    /**
     * Once more, with the main lens; then the person is asked. What fails before the first picture at 60 is tried
     * at 30 before that.
     */
    fun failed(error: String, now: Long): List<Do> = ifBusy {
        if (eye && pictureAt == null && !afterPhoto) {
            slower("failed", error, learn = error == SESSION_REFUSED, now)?.let { return@ifBusy it }
        }
        if (pictureAt?.let { now - it >= STEADY_MS } == true) tries = 0
        if (tries++ == 0) {
            if (!afterPhoto) lens = lens?.let { lenses().instead(it) }
            listOf(Do.Note("failed", error), Do.CloseCamera) + open(now)
        } else {
            end(CameraNo.Failed, At.Tap, Notice.Tap, "gave up", error)
        }
    }

    /** Holds until the PC calls anew. */
    fun stopPressed(): List<Do> {
        val standing = call ?: return emptyList()
        if (at == At.Stopped) return emptyList()
        memory.stopped = standing.call
        return end(CameraNo.Stopped, At.Stopped, Notice.Stopped, "stopped")
    }

    /** The PC wants another lens, size or part over the same connection, or what it gets already. */
    fun use(info: CameraInfo, now: Long): List<Do> = ifBusy {
        wants(info)
        val changed = change(now)
        // While the person drags this is twenty times a second: nothing else follows from it.
        if (changed.none { it is Do.OpenCamera }) changed else listOf(Do.Note("change")) + changed + notice() + wake(now)
    }

    /** The PC does not want it any more. */
    fun over(): List<Do> {
        val out = leave(null)
        call = null
        at = At.Waiting
        return out + idle() + Do.Wake(null)
    }

    fun heat(new: Heat, now: Long): List<Do> {
        if (new == heat) return emptyList()
        heat = new
        return when {
            busy && new == Heat.Critical -> end(CameraNo.TooHot, At.Hot, Notice.Hot, "too hot")
            busy -> change(now) + Do.Warm(new) + notice() + wake(now)
            at == At.Hot && new <= Heat.Warm -> open(now)
            else -> emptyList()
        }
    }

    fun tick(now: Long): List<Do> = ifBusy {
        if (pictureAt == null && now - askedAt >= limit()) {
            return@ifBusy failed(if (eye) "no picture" else "no answer", now)
        }
        if (cutAt?.let { now - it >= KEEP_OPEN_MS } == true) {
            // Home is gone.
            return@ifBusy listOf(Do.Note("no connection"), Do.Forget(call!!.call)) + over()
        }
        val connect = if (redialAt?.let { now >= it } == true) {
            redialAt = null
            listOf(Do.Connect(call!!.call))
        } else {
            emptyList()
        }
        connect + wake(now)
    }

    private fun limit() = if (eye) FRAME_MS else OPEN_MS

    private fun wake(now: Long): Do = Do.Wake(
        listOfNotNull(if (pictureAt != null) null else askedAt + limit(), redialAt, cutAt?.plus(KEEP_OPEN_MS))
            .minOrNull()?.let { (it - now).coerceAtLeast(1) },
    )

    private fun end(why: CameraNo, to: At, notice: Notice, note: String, error: String = ""): List<Do> {
        val out = leave(why)
        at = to
        return out + Do.Note(note, error) + show(notice) + Do.Wake(null)
    }

    /** Lets go of everything that costs something, and tells the PC why if there is a reason. */
    private fun leave(why: CameraNo?): List<Do> {
        val standing = call
        val line = lineAt != null
        val out = buildList {
            if (busy) {
                add(Do.CloseCamera)
                add(Do.Disconnect(if (line) why else null))
            }
            if (!line && why != null && standing != null) add(Do.SayNo(standing.call, why))
        }
        video = null
        made = null
        eye = false
        pictureAt = null
        lineAt = null
        cutAt = null
        redialAt = null
        return out
    }

    private fun notice() = show(if (lineAt == null && wasCut) Notice.Reconnecting else Notice.On, heat, video)

    private fun idle() = show(if (right) Notice.Ready else Notice.Again)

    private fun show(notice: Notice, heat: Heat = Heat.Fine, video: Video? = null): List<Do> {
        // How large it is matters to the person only when heat has changed it.
        val next = Do.Show(notice, heat, video.takeIf { heat != Heat.Fine })
        if (next == shown) return emptyList()
        shown = next
        return listOf(next)
    }

    private inline fun ifBusy(what: () -> List<Do>): List<Do> = if (busy) what() else emptyList()

    companion object {
        /** The camera must be open after this, and give a picture after that. */
        const val OPEN_MS = 5_000L
        const val FRAME_MS = 3_000L
        /** The camera stays open so long without a connection. */
        const val KEEP_OPEN_MS = 10_000L
        val REDIAL_MS = longArrayOf(500, 1_000, 2_000, 4_000)
        /** What held for so long was good; the next failure is another one. */
        const val STEADY_MS = 10_000L
    }
}
