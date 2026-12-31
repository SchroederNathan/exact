package android.hardware.camera2

import android.media.ImageReader
import android.os.Handler

class CameraManager {
    var cameraIdList = emptyArray<String>()
    val devices = mutableListOf<CameraDevice>()
    fun getCameraCharacteristics(id: String) = CameraCharacteristics(id)
    fun openCamera(id: String, callback: CameraDevice.StateCallback, handler: Handler) {
        check(id == "front")
        val camera = CameraDevice()
        devices.add(camera)
        handler.post { callback.onOpened(camera) }
    }
}

class CameraCharacteristics(private val id: String) {
    class Key<T>(val value: (String) -> T)
    operator fun <T> get(key: Key<T>): T? = key.value(id)
    fun getOutputSizes(format: Int) = listOf(Size(4, 2))
    companion object {
        const val LENS_FACING_FRONT = 0
        val LENS_FACING = Key { if (it == "front") 0 else 1 }
        val SENSOR_ORIENTATION = Key { 90 }
        val SCALER_STREAM_CONFIGURATION_MAP = Key { CameraCharacteristics(it) }
        val CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES = Key { listOf(Fps(30), Fps(60), Fps(90)) }
    }
}

class Size(val width: Int, val height: Int)
class Fps(val upper: Int)

class CameraDevice {
    abstract class StateCallback {
        abstract fun onOpened(camera: CameraDevice)
        abstract fun onError(camera: CameraDevice, error: Int)
        abstract fun onDisconnected(camera: CameraDevice)
    }
    companion object { const val TEMPLATE_PREVIEW = 1 }
    var closed = false
    lateinit var reader: ImageReader
    fun close() { closed = true }
    fun createCaptureRequest(template: Int) = CaptureRequest()
    fun createCaptureSession(outputs: List<ImageReader>, callback: CameraCaptureSession.StateCallback, handler: Handler) {
        reader = outputs.single()
        handler.post { callback.onConfigured(CameraCaptureSession(reader)) }
    }
}

class CaptureRequest {
    companion object { const val CONTROL_AE_TARGET_FPS_RANGE = 1 }
    var fps = 0
    lateinit var target: ImageReader
    fun addTarget(reader: ImageReader) { target = reader }
    fun set(key: Int, range: Fps) { fps = range.upper }
    fun build() = this
}

class CameraCaptureSession(val reader: ImageReader) {
    abstract class StateCallback {
        abstract fun onConfigured(session: CameraCaptureSession)
        abstract fun onConfigureFailed(session: CameraCaptureSession)
    }
    fun setRepeatingRequest(request: CaptureRequest, callback: Any?, handler: Handler) {
        check(request.target === reader && request.fps == 60)
        handler.post { reader.available(reader) }
    }
}
