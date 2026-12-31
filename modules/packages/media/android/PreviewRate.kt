package exact.modules.exact_media.photo

import android.app.Activity
import android.graphics.SurfaceTexture
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.CameraCharacteristics
import android.util.Range
import android.util.Size
import kotlin.math.abs
import kotlin.math.max

/** Preview uses the texture's timing, independent of the recorder and its encoder. */
internal open class RatedPreview(activity: Activity, facing: String, refuse: (Preview, String) -> Unit) :
    BasePreview(activity, facing, refuse) {
    private var ranges = emptyList<Range<Int>>()
    private var rate: Double? = null
    private var update: (() -> Unit)? = null

    override fun prepare(info: CameraCharacteristics, buffer: Size) {
        val map = info[CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP]
        val duration = map?.getOutputMinFrameDuration(SurfaceTexture::class.java, buffer) ?: 0L
        ranges = info[CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES].orEmpty().filter {
            it.upper > 0 && duration <= (1_001_000_000L + it.upper - 1) / it.upper
        }
    }

    private fun nearest() = rate?.let { asked ->
        ranges.minWithOrNull(compareBy<Range<Int>> {
            abs(it.upper - asked) / max(it.upper.toDouble(), asked)
        }.thenByDescending { it.lower })
    }

    override fun setRate(value: String?) {
        val next = value?.toDoubleOrNull()?.takeIf { it.isFinite() && it >= 1 }
        if (rate == next) return
        rate = next
        // A still or movie owns the session until it restores the preview.
        if (controlsPreview) {
            try { update?.invoke() } catch (_: Exception) { fail("failed") }
        }
    }

    override fun startPreview(session: CameraCaptureSession, request: CaptureRequest.Builder) {
        val key = CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE
        val default = request.build()[key]
        var current: Range<Int>? = null
        fun applyRate() {
            val range = nearest()
            if (streaming && range == current) return
            try {
                if (range != null || current != null) request.set(key, range ?: default)
                super.startPreview(session, request)
                current = range
            } catch (_: IllegalArgumentException) {
                // An unsupported live change leaves the previous request running.
                request.set(key, current ?: default)
                if (!streaming) super.startPreview(session, request)
            }
        }
        update = ::applyRate
        applyRate()
    }

    override fun close() {
        update = null
        super.close()
    }
}
