package exact.local.face_tracking

import android.Manifest.permission.CAMERA
import android.app.Activity
import android.app.Application
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.ImageFormat
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.media.Image
import android.media.ImageReader
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import exact.android.ExactModuleContext
import exact.local.avatar.AvatarVideo
import kotlin.coroutines.Continuation
import kotlin.coroutines.resume
import kotlin.coroutines.startCoroutine
import kotlin.coroutines.suspendCoroutine

private fun ExactModuleContext.tracker() = service(Tracker::class.java, ::Tracker)

suspend fun startFaceTracking(context: ExactModuleContext): Boolean {
    val tracker = context.tracker()
    return suspendCoroutine { reply -> tracker.main.post { tracker.start(context, reply) } }
}

suspend fun stopFaceTracking(context: ExactModuleContext) {
    val tracker = context.tracker()
    suspendCoroutine<Unit> { reply -> tracker.main.post { tracker.stop(reply) } }
}

private class Tracker : AutoCloseable {
    val main = Handler(Looper.getMainLooper())
    private var current: Capture? = null
    private var closed = false
    private val waiting = mutableListOf<Continuation<Boolean>>()
    private val worker = Handler(HandlerThread("Avatar camera").apply { start() }.looper)

    fun start(call: ExactModuleContext, reply: Continuation<Boolean>) {
        val activity = call.androidContext as? Activity
        if (closed || activity == null || call.stopped) return reply.resume(false)
        if (current != null && waiting.isEmpty()) return reply.resume(true)
        waiting.add(reply)
        if (current != null) return
        val capture = Capture(activity, worker, main) { source, ready ->
            if (source === current) {
                if (ready) answer(true) else stop()
            }
        }
        current = capture
        activity.registerActivityLifecycleCallbacks(capture)
        val permission: suspend () -> Boolean = {
            activity.checkSelfPermission(CAMERA) == PackageManager.PERMISSION_GRANTED ||
                call.requestPermission(CAMERA)
        }
        permission.startCoroutine(Continuation(reply.context) { result ->
            main.post {
                if (current === capture) {
                    if (result.getOrDefault(false) && !call.stopped && call.androidContext != null) {
                        worker.post { capture.open() }
                    } else stop()
                }
            }
        })
    }

    private fun answer(value: Boolean) {
        val replies = waiting.toList()
        waiting.clear()
        replies.forEach { it.resume(value) }
    }

    fun stop(reply: Continuation<Unit>? = null) {
        current?.retire()
        current = null
        answer(false)
        if (reply != null && !worker.post { reply.resume(Unit) }) reply.resume(Unit)
    }

    override fun close() {
        main.post {
            closed = true
            stop()
            worker.looper.quitSafely()
        }
    }
}

private class Capture(
    private val activity: Activity,
    private val worker: Handler,
    private val main: Handler,
    private val report: (Capture, Boolean) -> Unit,
) : CameraDevice.StateCallback(), Application.ActivityLifecycleCallbacks {
    @Volatile private var retired = false
    private var device: CameraDevice? = null
    private var images: ImageReader? = null
    private var video: AvatarVideo? = null
    private var orientation = 0
    private var pixels = IntArray(0)
    private lateinit var traits: CameraCharacteristics

    private fun receive(seconds: Double, values: FloatArray?) {
        // Copy values into the renderer here. A null sample resets the avatar.
    }

    fun open() = attempt {
        val manager = activity.getSystemService(CameraManager::class.java)!!
        val id = manager.cameraIdList.firstOrNull {
            manager.getCameraCharacteristics(it)[CameraCharacteristics.LENS_FACING] ==
                CameraCharacteristics.LENS_FACING_FRONT
        } ?: return@attempt fail()
        traits = manager.getCameraCharacteristics(id)
        orientation = traits[CameraCharacteristics.SENSOR_ORIENTATION]!!
        val sizes = traits[CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP]!!
            .getOutputSizes(ImageFormat.YUV_420_888)
        val size = sizes.minBy { kotlin.math.abs(it.width * it.height - 640 * 480) }
        pixels = IntArray(size.width * size.height)
        images = ImageReader.newInstance(size.width, size.height, ImageFormat.YUV_420_888, 2)
        video = AvatarVideo(activity) { time, values ->
            if (!retired || values == null) receive(time, values)
        }
        // Main can still close a late device after the session worker exits.
        if (!retired) manager.openCamera(id, this, main)
    }

    override fun onOpened(camera: CameraDevice) {
        if (retired) return camera.close()
        worker.post {
            device = camera
            attempt {
                val reader = checkNotNull(images)
                reader.setOnImageAvailableListener({ source ->
                    attempt {
                        source.acquireLatestImage()?.use { image ->
                            video?.accept(bitmap(image), image.timestamp / 1_000_000L)
                        }
                    }
                }, worker)
                camera.createCaptureSession(listOf(reader.surface), object : CameraCaptureSession.StateCallback() {
                    override fun onConfigureFailed(session: CameraCaptureSession) = fail()
                    override fun onConfigured(session: CameraCaptureSession) = attempt {
                        val request = camera.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW)
                        request.addTarget(reader.surface)
                        traits[CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES]
                            ?.filter { it.upper <= 60 }?.maxByOrNull { it.upper }?.let {
                                request.set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, it)
                            }
                        session.setRepeatingRequest(request.build(), null, worker)
                        main.post { report(this@Capture, true) }
                    }
                }, worker)
            }
        }
    }

    private fun attempt(body: () -> Unit) {
        if (retired) return
        try {
            body()
        } catch (error: Exception) {
            android.util.Log.w("FaceTracking", "Camera tracking stopped", error)
            fail()
        } catch (error: LinkageError) {
            android.util.Log.w("FaceTracking", "Cannot load Face Landmarker", error)
            fail()
        }
    }

    private fun fail() {
        main.post { report(this, false) }
    }

    override fun onDisconnected(camera: CameraDevice) {
        camera.close()
        fail()
    }

    override fun onError(camera: CameraDevice, error: Int) = onDisconnected(camera)

    fun retire() {
        retired = true
        activity.unregisterActivityLifecycleCallbacks(this)
        worker.post {
            device?.close()
            images?.close()
            video?.close()
        }
    }

    override fun onActivityStopped(activity: Activity) = report(this, false)
    override fun onActivityDestroyed(activity: Activity) = report(this, false)
    override fun onActivityCreated(activity: Activity, state: Bundle?) {}
    override fun onActivityStarted(activity: Activity) {}
    override fun onActivityResumed(activity: Activity) {}
    override fun onActivityPaused(activity: Activity) {}
    override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) {}

    // Read each plane at its own stride. Rotate into the output without mirroring.
    private fun bitmap(image: Image): Bitmap {
        val (y, u, v) = image.planes
        val luma = y.buffer
        val blue = u.buffer
        val red = v.buffer
        val yStride = y.rowStride
        // YUV_420_888 guarantees identical strides for both chroma planes.
        val uvStride = u.rowStride
        val pixelStride = u.pixelStride
        val w = image.width
        val h = image.height
        val turn = (orientation + 90 * activity.windowManager.defaultDisplay.rotation) % 360
        val step = when (turn) {
            90 -> h
            180 -> -1
            270 -> -h
            else -> 1
        }
        for (row in 0 until h) {
            var index = when (turn) {
                90 -> h - 1 - row
                180 -> (h - row) * w - 1
                270 -> (w - 1) * h + row
                else -> row * w
            }
            for (col in 0 until w) {
                val light = 298 * ((luma.get(row * yStride + col).toInt() and 255) - 16) + 128
                val chroma = row / 2 * uvStride + col / 2 * pixelStride
                val cb = (blue.get(chroma).toInt() and 255) - 128
                val cr = (red.get(chroma).toInt() and 255) - 128
                val r = ((light + 409 * cr) shr 8).coerceIn(0, 255)
                val g = ((light - 100 * cb - 208 * cr) shr 8).coerceIn(0, 255)
                val b = ((light + 516 * cb) shr 8).coerceIn(0, 255)
                pixels[index] = (255 shl 24) or (r shl 16) or (g shl 8) or b
                index += step
            }
        }
        val width = if (turn % 180 == 0) w else h
        return Bitmap.createBitmap(pixels, width, pixels.size / width, Bitmap.Config.ARGB_8888)
    }
}
