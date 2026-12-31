package exact.modules.exact_vision

import android.graphics.Bitmap
import android.graphics.ImageDecoder
import com.google.android.gms.tasks.Tasks
import com.google.mlkit.vision.common.InputImage
import com.google.mlkit.vision.face.Face
import com.google.mlkit.vision.face.FaceDetection
import com.google.mlkit.vision.face.FaceDetectorOptions
import com.google.mlkit.vision.face.FaceLandmark as Mark
import exact.android.ExactCallFailure
import exact.android.ExactModuleContext
import java.util.concurrent.CancellationException

internal fun faceMeasurement(value: Float): Double {
    require(value.isFinite())
    return value.toDouble()
}

internal fun eyeProbability(value: Float?) = value?.takeIf { it.isFinite() }?.toDouble()

private class Picture(val bitmap: Bitmap, val width: Double, val height: Double) {
    private val sx = width / bitmap.width
    private val sy = height / bitmap.height

    fun shape(face: Face): DetectedFace {
        val box = face.boundingBox
        val landmarks = mutableListOf<FaceLandmark>()
        fun mark(type: String, vararg ids: Int) {
            val points = ids.asList().mapNotNull { id ->
                face.getLandmark(id)?.position?.let {
                    VisionPoint(faceMeasurement(it.x) * sx, faceMeasurement(it.y) * sy)
                }
            }
            if (points.isNotEmpty()) landmarks.add(FaceLandmark(type, points))
        }
        mark("eye", Mark.LEFT_EYE)
        mark("eye", Mark.RIGHT_EYE)
        mark("mouth", Mark.MOUTH_LEFT, Mark.MOUTH_BOTTOM, Mark.MOUTH_RIGHT)
        mark("nose", Mark.NOSE_BASE)
        return DetectedFace(
            boundingBox = VisionBox(box.left * sx, box.top * sy, box.width() * sx, box.height() * sy),
            landmarks = landmarks,
            pose = FacePose(
                yaw = faceMeasurement(face.headEulerAngleY),
                pitch = faceMeasurement(face.headEulerAngleX),
                roll = -faceMeasurement(face.headEulerAngleZ),
            ),
            faceCaptureQuality = null,
            android = AndroidDetectedFace(
                eyeProbability(face.leftEyeOpenProbability), eyeProbability(face.rightEyeOpenProbability),
            ),
        )
    }
}

private fun ExactModuleContext.picture(image: String): Picture {
    var width = 0
    var height = 0
    val bitmap = withPicture(image) { fd, length ->
        decode(fd, length) { decoder, info, _ ->
            // ImageDecoder applies EXIF. Report the same upright space as Vision, but let
            // ML Kit work on at most 2048 pixels per side, even for a full camera still.
            val size = info.size
            if (size.width.toLong() * size.height !in 1L..128_000_000L) throw invalid()
            val side = maxOf(size.width, size.height)
            width = scaled(size.width, side)
            height = scaled(size.height, side)
            decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            decoder.setTargetSize(scaled(size.width, side, 2048), scaled(size.height, side, 2048))
        }
    }
    return Picture(bitmap, width.toDouble(), height.toDouble())
}

internal suspend fun detectFaces(context: ExactModuleContext, image: String, maxDetectedFaces: Long?): DetectedFaces {
    if (maxDetectedFaces != null && maxDetectedFaces < 1) {
        throw ExactCallFailure("invalidArgument", "Ask for at least one face.")
    }
    return context.reader().read(context) { detect(context, image, maxDetectedFaces ?: Long.MAX_VALUE) }
}

private fun detect(context: ExactModuleContext, image: String, limit: Long): DetectedFaces {
    val picture = context.picture(image)
    try {
        context.active()
        val options = FaceDetectorOptions.Builder()
            .setPerformanceMode(FaceDetectorOptions.PERFORMANCE_MODE_ACCURATE)
            .setLandmarkMode(FaceDetectorOptions.LANDMARK_MODE_ALL)
            .setClassificationMode(FaceDetectorOptions.CLASSIFICATION_MODE_ALL)
            .setMinFaceSize(0.1f)
            .build()
        val found = FaceDetection.getClient(options).use { client ->
            Tasks.await(client.process(InputImage.fromBitmap(picture.bitmap, 0)))
        }
        context.active()
        val count = minOf(limit, found.size.toLong()).toInt()
        val largest = found.sortedByDescending { it.boundingBox.width() * it.boundingBox.height() }.take(count)
        return DetectedFaces(largest.map(picture::shape), picture.width, picture.height)
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        throw ExactCallFailure("OperationError", "Face detection failed.", e)
    } finally {
        picture.bitmap.recycle()
    }
}
