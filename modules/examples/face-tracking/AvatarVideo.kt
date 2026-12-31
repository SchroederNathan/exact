package exact.local.avatar

import android.content.Context
import android.graphics.Bitmap
import com.google.mediapipe.framework.image.BitmapImageBuilder
import com.google.mediapipe.tasks.core.BaseOptions
import com.google.mediapipe.tasks.vision.core.RunningMode
import com.google.mediapipe.tasks.vision.facelandmarker.FaceLandmarker

/** Create, feed and close on one camera worker, with upright, unmirrored images. */
class AvatarVideo(context: Context, receive: (Double, FloatArray?) -> Unit) : AutoCloseable {
    private val frames = AvatarFrames(receive)
    private val tracker = FaceLandmarker.createFromOptions(
        context,
        FaceLandmarker.FaceLandmarkerOptions.builder()
            .setBaseOptions(BaseOptions.builder().setModelAssetPath("app_assets/face.task").build())
            .setRunningMode(RunningMode.VIDEO)
            .setOutputFaceBlendshapes(true)
            .setOutputFacialTransformationMatrixes(true)
            .build()
    )
    private var closed = false

    /** Takes ownership of the bitmap, including after stop. */
    @Synchronized
    fun accept(bitmap: Bitmap, timestampMs: Long) {
        try {
            if (closed) return
            frames.accept(timestampMs, bitmap.width.toFloat() / bitmap.height) {
                BitmapImageBuilder(bitmap).build().use { tracker.detectForVideo(it, timestampMs) }
            }
        } finally {
            if (!bitmap.isRecycled) bitmap.recycle()
        }
    }

    @Synchronized
    override fun close() {
        if (closed) return
        closed = true
        try {
            frames.close()
        } finally {
            tracker.close()
        }
    }
}
