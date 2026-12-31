package exact.modules.exact_media

import android.annotation.SuppressLint
import android.app.Activity
import android.app.Application
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CameraMetadata
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.params.OutputConfiguration
import android.hardware.camera2.params.SessionConfiguration
import android.media.AudioManager
import android.media.AudioRecordingConfiguration
import android.media.MediaRecorder
import android.os.Bundle
import android.os.Handler
import android.util.Range
import android.util.Size
import android.view.Surface
import exact.android.ExactModuleContext
import java.io.File
import java.util.concurrent.Executor
import kotlin.coroutines.Continuation
import kotlin.coroutines.suspendCoroutine
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/** What the app asks for. The camera gives the nearest that it offers. */
internal class MovieWish(val back: Boolean, val size: Size, val frameRate: Double, val maxDurationMs: Int)

/** The asked size as a camera lists it: longer side first, in the shape of 640 × 480 if a side is missing. */
internal fun pictureSize(width: Long?, height: Long?): Size {
    val across = width ?: height?.let { it * 4 / 3 } ?: 640
    val down = height ?: (across * 3 / 4)
    fun side(length: Long) = length.coerceIn(1, 1 shl 16).toInt()
    return Size(side(max(across, down)), side(min(across, down)))
}

/** The fitness distance of the web's constraints: https://www.w3.org/TR/mediacapture-streams/#dfn-fitness-distance */
private fun distance(offered: Int, asked: Double) = abs(offered - asked) / max(offered.toDouble(), asked)

/**
 * The rate and the size that are nearest to [wish] together, among those that [encodes] takes.
 * A range that starts low lets the camera slow down in the dark, so the highest start wins.
 */
internal fun nearest(
    ranges: List<Range<Int>>, sizes: List<Size>, wish: MovieWish, encodes: (Size, Int) -> Boolean,
): Pair<Range<Int>, Size>? = ranges.flatMap { range -> sizes.map { range to it } }
    .sortedWith(
        compareBy(
            { (range, size) ->
                distance(range.upper, max(wish.frameRate, 1.0)) +
                    distance(size.width, wish.size.width.toDouble()) + distance(size.height, wish.size.height.toDouble())
            },
            { (range, _) -> -range.lower },
        ),
    )
    .firstOrNull { (range, size) -> encodes(size, range.upper) }

/** How far a picture of the sensor is turned from upright while the display is turned by [display] degrees. */
internal fun turnOf(sensor: Int, display: Int, front: Boolean) =
    (if (front) sensor + display else sensor - display + 360) % 360

/** One movie, from [open] to [end]. All its work is on [thread]. */
internal open class MovieTake(
    protected val context: ExactModuleContext,
    private val activity: Activity,
    protected val thread: Handler,
    private val wish: MovieWish,
    val file: File,
) : Application.ActivityLifecycleCallbacks {
    /** The camera can answer after the thread ended, and has to be closed also then. */
    private val answers = Executor { if (!thread.post(it)) it.run() }
    private var opening: Continuation<Unit>? = null
    private var camera: CameraDevice? = null
    private var recorder: MovieRecorder? = null
    private var recording = false
    var ended = false
        private set
    var startMuted = false

    /** Why the take ended without a file. */
    @Volatile var failure: Throwable? = null
        private set

    /** Returns when the recorder runs. */
    open suspend fun open() = suspendCoroutine { reply ->
        thread.post {
            if (ended) {
                release()
                reply.resumeWith(Result.failure(IllegalStateException("Cancelled: stopped while opening the camera")))
            } else {
                opening = reply
                attempt {
                    activity.registerActivityLifecycleCallbacks(this)
                    check(!context.stopped) { "Unavailable: the app is in the background" }
                    choose(activity.getSystemService(CameraManager::class.java))
                }
            }
        }
    }

    private fun attempt(block: () -> Unit) {
        try {
            block()
        } catch (error: Exception) {
            end(error)
        }
    }

    fun abandon() {
        if (!recording) end()
    }

    /** Keeps what was written. The first call decides. */
    fun end(error: Exception = IllegalStateException("Cancelled: the recording did not start")) {
        if (ended) return
        ended = true
        activity.unregisterActivityLifecycleCallbacks(this)
        // The camera must not send pictures to a recorder that stops.
        closeCamera()
        // Without a picture `stop` throws, and the file is not a movie.
        failure = if (recording) runCatching { recorder?.stop() }.exceptionOrNull() else error
        release()
        if (failure != null) file.delete()
        opening?.resumeWith(Result.failure(error))
        opening = null
    }

    protected open fun closeCamera() { camera?.close() }

    protected open fun release() = releaseRecorder()

    protected fun releaseRecorder() {
        recorder?.release()
        recorder = null
    }

    open fun deliver(reply: Continuation<RecordingOutput>, output: RecordingOutput) {
        reply.resumeWith(Result.success(output))
    }

    @SuppressLint("MissingPermission")
    protected open fun choose(manager: CameraManager) {
        val lens = if (wish.back) CameraMetadata.LENS_FACING_BACK else CameraMetadata.LENS_FACING_FRONT
        // A camera that is not backward compatible, such as a depth sensor, need not give a recorder any picture.
        val (id, traits) = checkNotNull(
            manager.cameraIdList.map { it to manager.getCameraCharacteristics(it) }.minWithOrNull(
                compareBy(
                    { (_, traits) -> traits[CameraCharacteristics.LENS_FACING] != lens },
                    { (_, traits) ->
                        traits[CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES]
                            ?.contains(CameraMetadata.REQUEST_AVAILABLE_CAPABILITIES_BACKWARD_COMPATIBLE) != true
                    },
                ),
            ),
        ) { "Unavailable: this device has no camera" }
        val range = prepare(traits).first
        manager.openCamera(id, answers, object : CameraDevice.StateCallback() {
            override fun onOpened(device: CameraDevice) {
                if (ended) return device.close()
                camera = device
                attempt { configure(device, range, listOf(output)) }
            }
            override fun onDisconnected(device: CameraDevice) = lose(device, "Unavailable: another app took the camera")
            override fun onError(device: CameraDevice, error: Int) = lose(device, "Unavailable: camera error $error")
        })
    }

    private fun lose(device: CameraDevice, why: String) {
        camera = device
        if (ended) device.close() else end(IllegalStateException(why))
    }

    protected fun prepare(traits: CameraCharacteristics): Pair<Range<Int>, Size> {
        val sizes = traits[CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP]
            ?.getOutputSizes(MediaRecorder::class.java)
        check(!sizes.isNullOrEmpty()) { "Unavailable: the camera lists no size for a recording" }
        val format = checkNotNull(recordingFormat(traits, sizes.toList())) {
            "Unavailable: no encoder takes the camera's pictures"
        }
        prepareRecorder(traits, format)
        return format
    }

    protected fun recordingFormat(traits: CameraCharacteristics, sizes: List<Size>): Pair<Range<Int>, Size>? {
        val formats = RecordingFormats(traits)
        return nearest(formats.ranges.toList(), sizes, wish, formats::accepts)
    }

    protected fun prepareRecorder(traits: CameraCharacteristics, format: Pair<Range<Int>, Size>) {
        val (range, size) = format
        val rate = range.upper
        val front = traits[CameraCharacteristics.LENS_FACING] == CameraMetadata.LENS_FACING_FRONT
        @Suppress("DEPRECATION")
        val display = activity.windowManager.defaultDisplay.rotation * 90
        val writer = MovieRecorder(activity, thread, { end() }) { error ->
            recording = false
            end(error)
        }
        recorder = writer
        // 0.15 bits for each pixel is 4 Mbit/s for 1280 × 720 at 30 frames a second.
        val bits = (size.width.toLong() * size.height * rate * 15 / 100).coerceAtMost(100_000_000).toInt()
        val rotation = turnOf(traits[CameraCharacteristics.SENSOR_ORIENTATION] ?: 0, display, front)
        writer.prepare(size, rate, bits, rotation, wish.maxDurationMs, file, answers, Listener())
    }

    val activeRecorder get() = recorder?.takeIf { recording && !ended }

    /**
     * Android gives silence to the app while a call has the microphone. A microphone that was off from the start
     * is the person's choice, and the pictures go on.
     */
    private inner class Listener : AudioManager.AudioRecordingCallback() {
        private var heard = false
        override fun onRecordingConfigChanged(configs: List<AudioRecordingConfiguration>) {
            if (configs.isEmpty()) return
            if (configs.none { it.isClientSilenced }) heard = true else if (heard) end()
        }
    }

    protected val output: Surface get() = checkNotNull(recorder).surface

    protected fun configure(device: CameraDevice, range: Range<Int>, targets: List<Surface>) {
        val request = device.createCaptureRequest(CameraDevice.TEMPLATE_RECORD).run {
            for (target in targets) addTarget(target)
            set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, range)
            build()
        }
        val session = SessionConfiguration(
            SessionConfiguration.SESSION_REGULAR, targets.map(::OutputConfiguration), answers,
            object : CameraCaptureSession.StateCallback() {
                override fun onConfigured(ready: CameraCaptureSession) {
                    if (ended) return ready.close()
                    attempt { record(ready, request) }
                }
                override fun onConfigureFailed(failed: CameraCaptureSession) {
                    if (!ended) attempt { refused() }
                }
            },
        )
        // Some cameras choose their mode by the rate before the first picture.
        session.sessionParameters = request
        try {
            device.createCaptureSession(session)
        } catch (_: IllegalArgumentException) {
            refused()
        }
    }

    protected open fun refused() {
        error("Unavailable: the camera refused the recording")
    }

    protected open fun record(session: CameraCaptureSession, request: CaptureRequest) {
        checkNotNull(recorder).start(startMuted) { session.setRepeatingRequest(request, null, thread) }
        recording = true
        opening?.resumeWith(Result.success(Unit))
        opening = null
    }

    override fun onActivityStopped(activity: Activity) {
        thread.post { end() }
    }
    override fun onActivityCreated(activity: Activity, state: Bundle?) = Unit
    override fun onActivityStarted(activity: Activity) = Unit
    override fun onActivityResumed(activity: Activity) = Unit
    override fun onActivityPaused(activity: Activity) = Unit
    override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) = Unit
    override fun onActivityDestroyed(activity: Activity) = Unit
}
