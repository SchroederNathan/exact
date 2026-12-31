package android.hardware.camera2

import android.hardware.camera2.params.SessionConfiguration
import android.hardware.camera2.params.StreamConfigurationMap
import android.os.Handler
import android.util.Range
import android.util.Size
import android.view.Surface
import java.util.concurrent.Executor

object CameraMetadata {
    const val LENS_FACING_FRONT = 0
    const val LENS_FACING_BACK = 1
    const val REQUEST_AVAILABLE_CAPABILITIES_BACKWARD_COMPATIBLE = 0
    const val REQUEST_AVAILABLE_CAPABILITIES_DEPTH_OUTPUT = 8
}

class CameraCharacteristics(private val values: Map<Key<*>, Any>) {
    class Key<T>

    companion object {
        val LENS_FACING = Key<Int>()
        val SENSOR_ORIENTATION = Key<Int>()
        val REQUEST_AVAILABLE_CAPABILITIES = Key<IntArray>()
        val CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES = Key<Array<Range<Int>>>()
        val SCALER_STREAM_CONFIGURATION_MAP = Key<StreamConfigurationMap>()
    }

    @Suppress("UNCHECKED_CAST")
    operator fun <T> get(key: Key<T>): T? = values[key] as T?
}

object CameraManager {
    private val sizes = StreamConfigurationMap(arrayOf(Size(4000, 3000), Size(1920, 1080), Size(1280, 720), Size(640, 480)))
    private fun camera(facing: Int, turned: Int, vararg ranges: Range<Int>) = CameraCharacteristics(
        mapOf(
            CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES to
                intArrayOf(CameraMetadata.REQUEST_AVAILABLE_CAPABILITIES_BACKWARD_COMPATIBLE),
            CameraCharacteristics.LENS_FACING to facing,
            CameraCharacteristics.SENSOR_ORIENTATION to turned,
            CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES to ranges,
            CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP to sizes,
        ),
    )
    /** A sensor for distances, which has no picture for a recorder. */
    val depth = CameraCharacteristics(
        mapOf(
            CameraCharacteristics.LENS_FACING to CameraMetadata.LENS_FACING_BACK,
            CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES to
                intArrayOf(CameraMetadata.REQUEST_AVAILABLE_CAPABILITIES_DEPTH_OUTPUT),
            CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES to arrayOf(Range(30, 30)),
            CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP to StreamConfigurationMap(null),
        ),
    )
    val preview = camera(CameraMetadata.LENS_FACING_BACK, 90, Range(15, 30), Range(30, 60), Range(60, 60), Range(90, 90))
    var cameras = mapOf(
        "0" to camera(CameraMetadata.LENS_FACING_BACK, 90, Range(15, 30), Range(30, 30), Range(30, 60), Range(60, 60)),
        "1" to camera(CameraMetadata.LENS_FACING_FRONT, 270, Range(15, 30), Range(30, 30)),
    )
    /** Whether a camera opens at once. */
    var ready = true
    var last: CameraDevice? = null

    val cameraIdList get() = cameras.keys.toTypedArray()
    fun getCameraCharacteristics(id: String) = cameras.getValue(id)
    fun openCamera(id: String, executor: Executor, callback: CameraDevice.StateCallback) {
        val device = CameraDevice(id, callback)
        last = device
        if (ready) executor.execute { callback.onOpened(device) }
    }
}

class CameraDevice(val id: String, val callback: StateCallback) {
    abstract class StateCallback {
        abstract fun onOpened(device: CameraDevice)
        abstract fun onDisconnected(device: CameraDevice)
        abstract fun onError(device: CameraDevice, error: Int)
    }

    companion object {
        const val TEMPLATE_RECORD = 3
        const val TEMPLATE_STILL_CAPTURE = 2
        const val TEMPLATE_PREVIEW = 1
    }

    var maxMovieWidth = Int.MAX_VALUE
    var maxAnalysisWidth = Int.MAX_VALUE
    var refusePair = false
    var onConfigure: () -> Unit = {}
    var closed = false
    var rate: Range<Int>? = null
    var targets = emptyList<Surface>()
    val target get() = targets.lastOrNull()

    var rejectRate = false
    lateinit var builder: CaptureRequest.Builder
    fun createCaptureRequest(template: Int) = CaptureRequest.Builder().also { builder = it }
    fun createCaptureSession(session: SessionConfiguration) {
        check(!closed)
        targets = emptyList()
        onConfigure()
        rate = session.sessionParameters?.rate
        val next = CameraCaptureSession(this, session.outputs.map { it.surface })
        session.executor.execute {
            val unsupported = session.outputs.size == 3 && session.outputs.any {
                it.surface.readerWidth > maxAnalysisWidth || it.surface.movieWidth > maxMovieWidth
            }
            if (unsupported || (refusePair && session.outputs.size == 2)) session.callback.onConfigureFailed(next)
            else session.callback.onConfigured(next)
        }
    }
    fun close() {
        closed = true
        target?.events?.add("camera closed")
    }
}

class CameraCaptureSession(private val device: CameraDevice, private val outputs: List<Surface>) {
    abstract class StateCallback {
        abstract fun onConfigured(ready: CameraCaptureSession)
        abstract fun onConfigureFailed(failed: CameraCaptureSession)
    }

    fun close() {
        if (outputs == device.targets) device.targets = emptyList()
    }
    fun capture(request: CaptureRequest, callback: Any?, handler: Handler) {
        check(request.targets == outputs)
        outputs.single().capture()
    }
    fun setRepeatingRequest(request: CaptureRequest, callback: Any?, handler: Handler?) {
        require(!device.rejectRate)
        if (outputs.size == 1 && outputs.single().texture != null) device.rate = request.rate
        else check(request.rate == device.rate)
        check(request.targets.toSet() == outputs.toSet())
        device.targets = request.targets
        for (target in request.targets) target.events.add("pictures")
    }
}

class CaptureRequest(val rate: Range<Int>?, val targets: List<Surface>, private val defaultRate: Range<Int>? = null) {
    class Key<T>
    companion object {
        val CONTROL_AE_TARGET_FPS_RANGE = Key<Range<Int>>()
        val JPEG_QUALITY = Key<Byte>()
        val JPEG_ORIENTATION = Key<Int>()
    }

    operator fun get(key: Key<Range<Int>>) = rate ?: defaultRate
    class Builder {
        private var rate: Range<Int>? = null
        private val targets = mutableListOf<Surface>()
        fun addTarget(surface: Surface) { targets.add(surface) }
        fun set(key: Key<Int>, value: Int) { check(value == 0) }
        fun set(key: Key<Byte>, value: Byte) { check(value.toInt() == 100) }
        fun set(key: Key<Range<Int>>, value: Range<Int>?) { rate = value }
        fun build() = CaptureRequest(rate, targets, Range(30, 30))
    }
}
