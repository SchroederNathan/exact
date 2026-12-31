package exact.modules.exact_media

import android.app.Activity
import android.graphics.SurfaceTexture
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.params.StreamConfigurationMap
import android.media.MediaCodecList
import android.media.MediaRecorder
import android.os.Handler
import android.util.Range
import android.util.Size
import android.view.TextureView
import android.widget.FrameLayout
import exact.android.ExactCallFailure
import exact.android.ExactModule
import exact.android.ExactModuleContext
import exact.android.ExactNativeEvents
import exact.android.ExactPermissionDenied
import exact.android.app.Answer
import exact.android.app.Arguments
import exact.android.app.GeneratedLocalCalls
import exact.modules.exact_media.photo.Preview
import exact.modules.exact_media.photo.viewfinder
import exact.modules.exact_media.photo.watchSettings
import org.json.JSONObject
import org.json.JSONArray
import java.io.File
import java.util.concurrent.Executor
import java.util.concurrent.atomic.AtomicReference
import kotlin.coroutines.Continuation
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.startCoroutine
import kotlin.math.abs

private const val CAMERA = "android.permission.CAMERA"
private const val SOUND = "android.permission.RECORD_AUDIO"
private const val ID = "local/@exact/media"

private fun <T> same(found: T, expected: T, what: String) = check(found == expected) { "$what: $found, not $expected" }

private fun choices() {
    val offered = listOf(Range(15, 30), Range(30, 30), Range(24, 24), Range(7, 60), Range(60, 60))
    val sizes = listOf(Size(1920, 1080), Size(1280, 960), Size(1280, 720), Size(640, 480), Size(176, 144))
    fun nearest(ranges: List<Range<Int>>, rate: Double, size: Size = Size(640, 480)) =
        nearest(ranges, sizes, MovieWish(false, size, rate, 1)) { _, _ -> true }
    for ((asked, range) in listOf(
        60.0 to Range(60, 60), 30.0 to Range(30, 30), 29.97 to Range(30, 30), 25.0 to Range(24, 24),
        240.0 to Range(60, 60), 0.0 to Range(24, 24),
    )) same(nearest(offered, asked)?.first, range, "the range for $asked")
    same(nearest(offered.dropLast(1), 60.0)?.first, Range(7, 60), "the range that only ends at the rate")
    same(nearest(offered.take(2), 60.0)?.first, Range(30, 30), "the range of a slower camera")

    for ((asked, size) in listOf(
        pictureSize(null, null) to Size(640, 480),
        pictureSize(1280, 720) to Size(1280, 720),
        pictureSize(720, 1280) to Size(1280, 720),
        pictureSize(1300, 700) to Size(1280, 720),
        pictureSize(null, 480) to Size(640, 480),
        pictureSize(Long.MAX_VALUE, 1) to Size(1920, 1080),
    )) same(nearest(offered, 30.0, asked)?.second, size, "the size for $asked")
}

internal class Clip(val width: Long?, val height: Long?, val rate: Double?, val bytes: Long?, val path: String?, val lasts: Long)

internal class App {
    val activity = Activity()
    val context = ExactModuleContext(androidContext = activity)
    val calls = GeneratedLocalCalls()
    val asked = mutableListOf<String>()
    var answer = true
    val recorder get() = MediaRecorder.last
    val camera get() = checkNotNull(CameraManager.last)
    val files get() = File(activity.cacheDir, "tmp").list().orEmpty().size

    init {
        context.permissions = { names ->
            val name = names.single()
            asked.add(name)
            if (answer) activity.granted.add(name)
            mapOf(name to answer)
        }
    }

    fun call(name: String, arguments: ByteArray = byteArrayOf(6, 0, 0, 0, 0)): () -> Result<ByteArray>? {
        val reply = AtomicReference<Result<ByteArray>?>()
        suspend { calls.invoke(context, ID, name, arguments) { _, _, _, _ -> error("view") } }
            .startCoroutine(Continuation(EmptyCoroutineContext, reply::set))
        return reply::get
    }

    fun start(
        facing: String? = null, width: Double? = null, height: Double? = null, rate: Double? = null, lasts: Double? = null,
    ) = call(
        "startVideoRecording",
        Answer().run {
            list(listOf(Unit), 1) {
                record(5) {
                    option(facing, ::text)
                    option(rate, ::number)
                    option(height, ::number)
                    option(lasts, ::number)
                    option(width, ::number)
                }
            }
            finish()
        },
    )

    fun stop(): Result<Clip> = checkNotNull(call("stopVideoRecording")()) { "stop did not answer" }.map {
        val args = Arguments(it)
        args.record(7) {
            val lasts = args.integer()
            check(!args.boolean()) { "the file is not fragmented" }
            val rate = args.option(args::number)
            val height = args.option(args::integer)
            val path = args.option(args::text)
            val bytes = args.option(args::integer)
            Clip(args.option(args::integer), height, rate, bytes, path, lasts)
        }.also { args.end() }
    }

    /** The recording ended by itself, and its file waits for the app. */
    fun keeps(why: String) {
        check(recorder.state == "released" && camera.closed && activity.watchers.isEmpty()) { "$why did not end the recording" }
        check(start()()?.isFailure == true) { "a new recording took the place of one that nobody collected" }
        val clip = stop().getOrThrow()
        check(File(activity.cacheDir, "tmp/${clip.path?.removePrefix("app:/tmp/")}").length() == clip.bytes) { "$why lost the file" }
    }
}

private fun slowEncoder() {
    val app = App()
    MediaCodecList.fastest = 30
    app.start("environment", 1280.0, 720.0, 60.0)()!!.getOrThrow()
    same(app.recorder.size to app.recorder.rate, (1280 to 720) to 30, "the recorder with a slow encoder")
    same(app.camera.rate, Range(30, 30), "the camera with a slow encoder")
    app.stop().getOrThrow()
    MediaCodecList.fastest = 0
    val why = app.start()()?.exceptionOrNull()?.message.orEmpty()
    check("no encoder" in why) { "the reason without an encoder: $why" }
    MediaCodecList.fastest = 60
}

private fun brokenRecorder() {
    val app = App()
    app.start()()!!.getOrThrow()
    app.recorder.fail()
    same(app.recorder.surface.events, listOf("pictures", "camera closed", "recorder released"), "the end after an error")
    val why = app.stop().exceptionOrNull()?.message.orEmpty()
    check("recorder error 1" in why && app.files == 0) { "the answer after an error: $why" }
    app.start()()!!.getOrThrow()
    app.stop().getOrThrow()
}

private fun distanceSensor() {
    val app = App()
    val cameras = CameraManager.cameras
    CameraManager.cameras = mapOf("9" to CameraManager.depth) + cameras
    app.start("environment")()!!.getOrThrow()
    same(app.camera.id, "0", "the camera beside a distance sensor")
    app.stop().getOrThrow()
    CameraManager.cameras = mapOf("9" to CameraManager.depth)
    val why = app.start("environment")()?.exceptionOrNull()?.message.orEmpty()
    check("lists no size" in why) { "the reason without sizes: $why" }
    CameraManager.cameras = cameras
}

/** The sound recorder and still photo encoder reply from their own workers. */
private fun settled(reply: () -> Result<ByteArray>?) {
    val deadline = System.nanoTime() + 20_000_000_000
    while (reply() == null) check(System.nanoTime() < deadline) { "the worker did not answer" }
    reply()!!.getOrThrow()
}

/** The two recorders of an app share its microphone. */
private fun oneMicrophone() {
    val app = App()
    // The worker of the sound recorder keeps a failed test alive until the session closes.
    try {
        app.start()()!!.getOrThrow()
        check(app.call("startAudioRecording")()?.isFailure == true) { "a sound recording started beside a video" }
        app.stop().getOrThrow()
        settled(app.call("startAudioRecording"))
        check(app.start()()?.isFailure == true) { "a video started beside a sound recording" }
        settled(app.call("stopAudioRecording"))
        app.start()()!!.getOrThrow()
        app.stop().getOrThrow()
    } finally {
        app.calls.close()
    }
}

private class Screen(private val app: App) {
    private val reports = java.util.concurrent.LinkedBlockingQueue<JSONObject>()
    fun report(): JSONObject {
        val event = checkNotNull(reports.poll(5, java.util.concurrent.TimeUnit.SECONDS))
        return (event["args"] as JSONArray).items.single() as JSONObject
    }

    private val events = ExactNativeEvents({ _, _ ->
        val event = JSONObject.sent.last()
        if (event["exact:event"] == "settingschange") reports.add(event)
    }, { _, _, _ -> })
    val finder = viewfinder(app.context).create(object : ExactModule(app.context) {}, emptyMap(), events)
    private val view = finder.view as FrameLayout
    lateinit var texture: SurfaceTexture
    val listener get() = checkNotNull((view.children.single() as TextureView).surfaceTextureListener)

    init { view.onVisibilityAggregated(true) }

    fun open() {
        val preview = view.children.single() as TextureView
        texture = SurfaceTexture()
        listener.onSurfaceTextureAvailable(texture, preview.width, preview.height)
    }

    fun picture() {
        check(app.camera.targets.any { it.texture === texture }) { "No repeating preview request" }
        listener.onSurfaceTextureUpdated(texture)
    }

    fun stop() {
        val reply = app.call("stopVideoRecording")
        picture()
        reply()!!.getOrThrow()
    }
    fun turn() = finder.setProps(mapOf("facingMode" to "user"))

    fun close() {
        finder.destroy()
        app.calls.close()
        app.context.close()
    }
}

private fun incompleteCameraReports() {
    val buffer = Size(320, 240)
    val sizes = arrayOf(buffer, buffer, Size(0, 240), Size(320, -1))
    val range = Range(30, 30)
    fun limits(vararg ranges: Range<Int>, unreadable: Boolean = false): JSONObject {
        val info = CameraCharacteristics(mapOf(
            CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP to StreamConfigurationMap(sizes, unreadable),
            CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES to ranges,
        ))
        val preview = Preview(Activity(), "environment") { _, reason -> error(reason) }
        val reply = java.util.concurrent.CompletableFuture<JSONObject>()
        preview.report = { reply.complete(it) }
        preview.watchSettings(info, buffer)(CaptureRequest(null, emptyList()))
        val report = reply.get(5, java.util.concurrent.TimeUnit.SECONDS)
        same((report["settings"] as JSONObject)["frameRate"], JSONObject.NULL, "unknown preview rate")
        return report["capabilities"] as JSONObject
    }
    same(limits()["frameRate"], JSONObject.NULL, "no recording formats")
    same(limits(unreadable = true)["frameRate"], JSONObject.NULL, "failed capability query")
    val offered = limits(Range(0, 0), range, range)
    val format = (offered["formats"] as JSONArray).items.single() as JSONObject
    same(format["width"] to format["height"], 320 to 240, "one usable size with unknown duration")
    same((format["frameRate"] as JSONObject)["max"], 30, "the valid range beside a zero rate")
}

private fun previewRate() {
    val app = App()
    app.activity.granted.add(CAMERA)
    val screen = Screen(app)
    val cameras = CameraManager.cameras
    fun ask(rate: String) = screen.finder.setProps(mapOf("frameRate" to rate))
    fun reported() = (screen.report()["settings"] as JSONObject)["frameRate"]
    try {
        CameraManager.cameras = mapOf("0" to CameraManager.preview)
        ask("60")
        screen.open()
        screen.picture()
        val camera = app.camera
        same(camera.rate, Range(60, 60), "fixed preview range")
        same(reported(), 60, "initial rate")
        camera.onConfigure = { error("rate change rebuilt the session") }
        ask("24")
        same(camera.rate, Range(15, 30), "nearest preview range")
        same(reported(), 30, "fallback")
        ask("60")
        same(reported(), 60, "live change")
        ask("90")
        same(camera.rate, Range(60, 60), "texture timing excludes 90 fps")
        screen.finder.setProps(emptyMap())
        same(camera.rate, Range(30, 30), "clear restores the template")
        camera.rejectRate = true
        ask("60")
        camera.rejectRate = false
        screen.finder.setProps(emptyMap())
        same(camera.rate, Range(30, 30), "rejected change keeps the preview")
        same(camera.builder.build().rate, camera.rate, "builder matches the running preview")
        check(app.camera === camera)
    } finally {
        screen.close()
        CameraManager.cameras = cameras
    }
}

private fun cameraReports() {
    val app = App()
    app.activity.granted.add(CAMERA)
    val screen = Screen(app)
    for (lens in listOf("environment", "user")) {
        if (lens == "user") screen.turn()
        screen.open()
        screen.picture()
        screen.picture()
        val report = screen.report()
        val settings = report["settings"] as JSONObject
        same(settings["facingMode"], lens, "active lens")
        same(settings["width"] to settings["height"], 1280 to 720, "preview buffer")
        same(app.camera.rate, null, "no preview override")
        same(settings["frameRate"], 30, "preview target")
        val capabilities = report["capabilities"] as JSONObject
        val formats = (capabilities["formats"] as JSONArray).items.map { it as JSONObject }
        val fast = formats.filter { (it["frameRate"] as JSONObject)["max"] == 60 }
        same(fast.map { it["width"] }.toSet(), if (lens == "user") emptySet() else setOf(1280), "60 fps sizes")
        same((capabilities["frameRate"] as JSONObject)["max"], if (lens == "user") 30 else 60, "lens maximum")
    }
    screen.close()
}

private fun openingPreview() {
    val app = App()
    app.activity.granted.add(SOUND)
    app.activity.request = { check(it == CAMERA) }
    val screen = Screen(app)
    app.context.permissions = { names ->
        app.activity.granted.add(names.single())
        app.activity.watchers.single().onActivityResumed(app.activity)
        names.associateWith { true }
    }
    val timeout = app.start()
    check(timeout() == null) { "Start did not wait for the opening preview" }
    val timer = Handler.timers.keys.single()
    check(Handler.timers.remove(timer)!! in 1..5000L)
    timer.run()
    check((timeout()?.exceptionOrNull() as ExactCallFailure).code == "CameraUnavailable")
    val start = app.start()
    check(start() == null) { "Start did not wait for the opening preview: ${start()}" }
    screen.open()
    val camera = app.camera
    screen.picture()
    start()!!.getOrThrow()
    check(app.camera === camera && camera.targets.size == 2 && Handler.timers.isEmpty())
    screen.stop()
    screen.close()
}

private fun promptSwitch() {
    val app = App()
    app.activity.granted.add(CAMERA)
    val screen = Screen(app)
    screen.open()
    screen.picture()
    val rear = app.camera
    app.context.permissions = { names ->
        check(names.single() == SOUND)
        screen.turn()
        screen.open()
        screen.picture()
        app.activity.granted.add(SOUND)
        names.associateWith { true }
    }
    app.start("environment")()!!.getOrThrow()
    check(rear.closed && app.camera.id == "1" && app.camera.targets.size == 2) { "Recorded a stale lens" }
    screen.stop()
    screen.close()
}

private fun delayedSwitch() {
    val app = App()
    app.activity.granted.add(CAMERA)
    val screen = Screen(app)
    screen.open()
    screen.picture()
    val rear = app.camera
    app.start()()!!.getOrThrow()
    val pending = mutableListOf<Runnable>()
    Handler.pending = pending
    val listener = screen.listener
    val texture = screen.texture
    screen.turn()
    screen.open()
    check(!listener.onSurfaceTextureDestroyed(texture))
    Handler.pending = null
    check(app.camera === rear && !rear.closed) { "Opened the front camera before the rear take ended" }
    pending.forEach { it.run() }
    check(rear.closed && app.stop().getOrThrow().bytes == 4096L)
    check(texture.released)
    screen.picture()
    check(app.camera.id == "1" && !app.camera.closed && app.camera.targets.size == 1)
    screen.close()
}

private fun delayedRestore(restart: Boolean) {
    val app = App()
    app.activity.granted.add(CAMERA)
    val screen = Screen(app)
    screen.open()
    screen.picture()
    app.start()()!!.getOrThrow()
    val posted = ArrayDeque<Runnable>()
    app.activity.mainExecutor = Executor { posted.addLast(it) }
    val stop = app.call("stopVideoRecording")
    check(stop() == null) { "Stop answered before preview configuration" }
    posted.removeFirst().run()
    // A queued texture update from the recording cannot satisfy the stop.
    screen.listener.onSurfaceTextureUpdated(screen.texture)
    check(stop() == null)
    val second = if (restart) app.start() else null
    check(second?.invoke() == null) { "Borrowed before preview restoration finished" }
    posted.removeFirst().run()
    check(stop() == null) { "Stop answered before the first preview picture" }
    screen.picture()
    stop()!!.getOrThrow()
    app.activity.mainExecutor = Executor { it.run() }
    if (second == null) {
        app.call("takePhoto")()!!.getOrThrow()
    } else {
        second()!!.getOrThrow()
        check(app.camera.targets.size == 2)
        screen.stop()
    }
    screen.close()
}

private fun missingPicture() {
    val app = App()
    app.activity.granted.add(CAMERA)
    val screen = Screen(app)
    screen.open()
    screen.picture()
    app.start()()!!.getOrThrow()
    val stop = app.call("stopVideoRecording")
    check(stop() == null)
    Handler.timers.keys.single().run()
    check((stop()?.exceptionOrNull() as ExactCallFailure).code == "CameraUnavailable")
    screen.picture()
    screen.close()
}

private fun refusedPair() {
    val app = App()
    app.activity.granted.add(CAMERA)
    val screen = Screen(app)
    screen.open()
    screen.picture()
    val camera = app.camera
    camera.refusePair = true
    check(app.start()()?.isFailure == true)
    check(app.camera === camera && !camera.closed)
    screen.picture()
    camera.refusePair = false
    app.start()()!!.getOrThrow()
    screen.stop()
    screen.close()
}

private fun behindPreview() {
    val app = App()
    app.activity.granted.add(CAMERA)
    val preview = Screen(app)
    preview.open()
    preview.picture()
    val listener = preview.listener
    val texture = preview.texture
    val finder = preview.finder
    val camera = app.camera
    val screen = camera.targets.single()
    fun record() {
        preview.picture()
        camera.onConfigure = {}
        app.start(width = 1280.0, height = 720.0, rate = 60.0, lasts = 5000.0)()!!.getOrThrow()
        check(app.camera === camera) { "Recording opened a second camera" }
        same(camera.rate, Range(60, 60), "the shared rate")
        same(camera.targets.toSet(), setOf(screen, app.recorder.surface), "the shared request")
    }
    fun rate() = (preview.report()["settings"] as JSONObject)["frameRate"]
    same(rate(), 30, "preview before recording")
    listener.onSurfaceTextureSizeChanged(texture, 240, 320)
    settled(app.call("takeStillPhoto"))
    preview.picture()
    record()
    same(rate(), 60, "preview during recording")
    finder.setProps(mapOf("frameRate" to "24"))
    same(camera.rate, Range(60, 60), "recording owns the rate")
    preview.picture()
    val failure = app.call("takeStillPhoto")()?.exceptionOrNull()
    check((failure as? ExactCallFailure)?.code == "CameraUnavailable") { "Still during recording: $failure" }
    same(camera.targets.toSet(), setOf(screen, app.recorder.surface), "recording after refused still")
    var restored = ""
    camera.onConfigure = { restored = app.recorder.state }
    app.recorder.inform(MediaRecorder.MEDIA_RECORDER_INFO_MAX_DURATION_REACHED)
    check(!camera.closed && camera.targets.single() === screen)
    preview.picture()
    check(app.stop().getOrThrow().bytes == 4096L)
    same(rate(), 30, "restored preview")
    same(camera.rate, Range(30, 30), "pending preview request")
    record()
    preview.stop()
    check(!camera.closed && camera.targets.single() === screen)
    record()
    val pending = mutableListOf<Runnable>()
    Handler.pending = pending
    finder.destroy()
    val releasedByView = listener.onSurfaceTextureDestroyed(texture)
    val closedEarly = camera.closed || "released" in screen.events || releasedByView
    Handler.pending = null
    pending.forEach { it.run() }
    check(restored == "released" && !closedEarly) {
        "Preview resumed with recorder $restored, released camera or surface before stop: $closedEarly"
    }
    check(camera.closed && app.recorder.state == "released")
    check("released" in screen.events && texture.released)
    check(app.stop().getOrThrow().bytes == 4096L)
    app.calls.close()
    app.context.close()
}

suspend fun main() {
    choices()
    val app = App()
    check(app.calls.presentation(ID, "startVideoRecording") == setOf(CAMERA, SOUND)) { "the call cannot ask for its permissions" }

    app.answer = false
    check(app.start()()?.exceptionOrNull() is ExactPermissionDenied) { "a refusal has no code" }
    same(app.asked, listOf(CAMERA), "the questions after a refusal")
    check(CameraManager.last == null && app.stop().isFailure) { "a refused recording ran" }
    app.answer = true
    app.asked.clear()
    app.start("environment", 1280.0, 720.0, 60.0, 5000.0)()!!.getOrThrow()
    same(app.asked, listOf(CAMERA, SOUND), "the questions")
    same(app.camera.id to app.camera.rate, "0" to Range(60, 60), "the camera and its rate")
    val asked = app.recorder
    same(listOf(asked.rate, asked.turn, asked.longest), listOf(60, 90, 5000), "the recorder's rate, turn and length")
    check(app.start()()?.isFailure == true) { "two recordings ran" }
    asked.inform(MediaRecorder.MEDIA_RECORDER_INFO_MAX_DURATION_REACHED)
    check(asked.state == "released" && app.camera.closed) { "the length did not end the recording" }
    val clip = app.stop().getOrThrow()
    same(listOf(clip.width, clip.height, clip.bytes, clip.lasts), listOf(720L, 1280L, 4096L, 5020L), "the upright clip")
    check(abs(checkNotNull(clip.rate) - 60.004) < 0.001) { "the rate is not that of the pictures: ${clip.rate}" }
    check(app.stop().isFailure) { "one recording was collected twice" }

    // On its side, the front camera gives a wide picture without a turn.
    app.asked.clear()
    app.activity.windowManager.defaultDisplay.rotation = 1
    app.start(rate = 60.0, lasts = 1e9)()!!.getOrThrow()
    same(app.asked, emptyList(), "the questions with both permissions")
    same(app.camera.id to app.camera.rate, "1" to Range(30, 30), "the camera without options")
    same(listOf(app.recorder.turn, app.recorder.longest), listOf(0, 600_000), "the turn and the longest length")
    app.stop().getOrThrow().let { same(it.width to it.height, 640L to 480L, "the wide clip") }
    same(
        app.recorder.surface.events, listOf("pictures", "camera closed", "recorder stopped", "recorder released"),
        "the order of the end",
    )
    app.start("environment", 640.0, 480.0, 60.0)()!!.getOrThrow()
    same(app.recorder.size to app.recorder.rate, (640 to 480) to 30, "the nearest pair the sensor delivers")
    app.stop().getOrThrow()
    app.start("environment", 1920.0, 1080.0, 60.0)()!!.getOrThrow()
    same(app.recorder.size to app.recorder.rate, (1920 to 1080) to 30, "the nearest pair that the encoder takes")

    app.camera.callback.onDisconnected(app.camera)
    app.keeps("a lost camera")
    app.start()()!!.getOrThrow()
    app.activity.watchers.single().onActivityStopped(app.activity)
    app.keeps("the background")
    app.start()()!!.getOrThrow()
    app.recorder.hear(silenced = false)
    app.recorder.hear(silenced = true)
    app.keeps("a call")
    app.start()()!!.getOrThrow()
    app.recorder.hear(silenced = true)
    check(app.recorder.state == "recording") { "a microphone that is off ended the pictures" }
    app.stop().getOrThrow()

    MediaRecorder.pictures = 1
    app.start()()!!.getOrThrow()
    app.stop().getOrThrow().let { same(it.rate to it.bytes, null to 4096L, "the clip with one picture") }

    slowEncoder()
    brokenRecorder()
    distanceSensor()
    oneMicrophone()
    previewRate()
    behindPreview()
    delayedSwitch()
    cameraReports()
    incompleteCameraReports()
    openingPreview()
    promptSwitch()
    delayedRestore(restart = false)
    delayedRestore(restart = true)
    refusedPair()
    analyzeTake()
    missingPicture()

    val before = app.files
    MediaRecorder.pictures = 0
    app.start()()!!.getOrThrow()
    check(app.stop().isFailure && app.files == before) { "a file without a picture stayed" }
    MediaRecorder.pictures = 299
    CameraManager.ready = false
    val opening = app.start()
    check(opening() == null) { "the call returned before the camera was open" }
    check(app.stop().isFailure && opening()?.isFailure == true) { "stop did not end the opening" }
    app.camera.callback.onOpened(app.camera)
    check(app.camera.closed && app.files == before) { "a camera that opened late stayed open" }
    app.context.stopped = true
    CameraManager.ready = true
    check(app.start()()?.isFailure == true && app.files == before) { "a recording started in the background" }
    app.context.stopped = false

    app.start()()!!.getOrThrow()
    app.calls.close()
    check(app.recorder.state == "released" && app.camera.closed && app.files == 0) { "the session left a recording or a file" }
}

private suspend fun analyzeTake() {
    val app = App()
    app.activity.granted.add(CAMERA)
    val starts = MediaRecorder.starts
    val subscription = attachVideoAnalyzer(app.context) {}
    val missing = app.start()()?.exceptionOrNull()
    check((missing as ExactCallFailure).code == "CameraUnavailable")
    subscription.close()
    val screen = Screen(app)
    screen.open()
    screen.picture()
    val camera = app.camera
    exact.local.counter.countFrames(app.context)
    val duplicate = runCatching { attachVideoAnalyzer(app.context) {} }.exceptionOrNull()
    check((duplicate as ExactCallFailure).code == "AnalyzerBusy")
    camera.maxAnalysisWidth = 0
    fun refused(width: Double, height: Double, preparations: Int) {
        val before = MediaRecorder.preparations
        val error = app.start(width = width, height = height)()?.exceptionOrNull()
        check((error as? ExactCallFailure)?.code == "UnsupportedVideoAnalysis") { "Unexpected refusal: $error" }
        same(MediaRecorder.preparations - before, preparations, "recorders prepared")
        check(MediaRecorder.starts == starts && app.files == 0 && app.recorder.state == "released")
        screen.picture()
    }
    refused(1280.0, 720.0, 2)
    refused(640.0, 480.0, 1)
    MediaCodecList.minimumWidth = 1280
    refused(1280.0, 720.0, 1)
    MediaCodecList.minimumWidth = 0
    camera.maxAnalysisWidth = 320
    app.start(width = 1280.0, height = 720.0, lasts = 5000.0)()!!.getOrThrow()
    val targets = camera.targets
    check(targets.size == 3 && app.recorder.surface in targets)
    val surface = targets.single { it.reader != null }
    val pending = mutableListOf<Runnable>()
    val images = checkNotNull(surface.reader)
    Handler.pending = pending
    surface.capture()
    repeat(3) { surface.capture() }
    check(images.acquired == 4 && images.closed == 3)
    Handler.pending = null
    pending.single().run()
    check(images.closed == 4)
    check(exact.local.counter.endCount(app.context) == 1.0)
    repeat(3) { surface.capture() }
    check(images.acquired == 7 && images.closed == 7)
    check(exact.local.counter.endCount(app.context) == 1.0)
    check(camera.targets === targets && app.recorder.state == "recording")
    screen.stop()
    exact.local.counter.countFrames(app.context)
    camera.maxMovieWidth = 640
    app.start(width = 1280.0, height = 720.0)()!!.getOrThrow()
    check(app.recorder.size == 640 to 480)
    screen.stop()
    exact.local.counter.endCount(app.context)
    camera.maxMovieWidth = Int.MAX_VALUE
    camera.maxAnalysisWidth = Int.MAX_VALUE
    camera.onConfigure = {
        camera.onConfigure = {}
        throw IllegalArgumentException("Unsupported surfaces")
    }
    var callbacks = 0
    attachVideoAnalyzer(app.context) {
        callbacks++
        error("Analyzer failed")
    }
    app.start()()!!.getOrThrow()
    val retry = camera.targets.single { it.reader != null }
    check(retry.readerWidth == 320)
    repeat(2) { retry.capture() }
    check(callbacks == 1 && retry.reader?.closed == 2)
    screen.stop()
    app.start()()!!.getOrThrow()
    check(camera.targets.size == 2)
    screen.stop()
    screen.close()
}
