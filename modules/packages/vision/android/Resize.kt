package exact.modules.exact_vision

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorSpace
import android.graphics.ImageDecoder
import android.graphics.Paint
import android.graphics.Rect
import exact.android.ExactCallFailure
import exact.android.ExactModuleContext
import java.io.ByteArrayOutputStream
import kotlin.math.roundToInt
import kotlin.math.sqrt

internal suspend fun resizeImage(
    context: ExactModuleContext, image: String, crop: VisionBox?, maxSide: Long?, maxBytes: Long?, quality: Double?,
): ResizedImage {
    fun require(holds: Boolean, detail: String) {
        if (!holds) throw ExactCallFailure("invalidArgument", detail)
    }
    val most = maxSide ?: 2048
    val first = quality ?: 0.9
    require(most in 1..4096, "Choose a maxSide from 1 to 4096 pixels.")
    require(first in 0.0..1.0, "Choose a quality from 0 to 1.")
    require((maxBytes ?: 1) > 0, "Choose a maxBytes of at least 1.")
    return context.reader().read(context) {
        val copies = context.copies()
        val picture = context.withPicture(image) { fd, length ->
            if (crop != null) region(fd, crop) else decode(fd, length) { decoder, info, _ ->
                // The size here is already upright.
                val (width, height) = info.size.run { width to height }
                if (width.toLong() * height !in 1L..128_000_000L) throw invalid()
                val side = maxOf(width, height)
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                decoder.setTargetColorSpace(ColorSpace.get(ColorSpace.Named.SRGB))
                decoder.setTargetSize(scaled(width, side, most.toInt()), scaled(height, side, most.toInt()))
            }
        }
        try {
            var side = minOf(most.toInt(), maxOf(picture.width, picture.height))
            var level = first
            repeat(6) {
                context.active()
                val copy = picture.onWhite(side)
                val jpeg = try {
                    ByteArrayOutputStream().also {
                        check(copy.compress(Bitmap.CompressFormat.JPEG, (level * 100).roundToInt(), it))
                    }
                } finally {
                    copy.recycle()
                }
                if (maxBytes == null || jpeg.size() <= maxBytes) {
                    val path = copies.save(context, "jpg") { jpeg.writeTo(it) }
                    return@read ResizedImage(
                        path = path, size = jpeg.size().toLong(),
                        width = copy.width.toLong(), height = copy.height.toLong(),
                    )
                }
                if (level > 0.75) {
                    level = 0.75
                } else {
                    side = maxOf(1, (side * 0.95 * sqrt(maxBytes.toDouble() / jpeg.size())).toInt())
                }
            }
            throw ExactCallFailure("OperationError", "No copy of this picture fits in maxBytes.")
        } finally {
            picture.recycle()
        }
    }
}

private fun Bitmap.onWhite(side: Int): Bitmap {
    val most = maxOf(width, height)
    val copy = Bitmap.createBitmap(scaled(width, most, side), scaled(height, most, side), Bitmap.Config.ARGB_8888)
    Canvas(copy).apply {
        drawColor(Color.WHITE)
        drawBitmap(this@onWhite, null, Rect(0, 0, copy.width, copy.height), Paint(Paint.FILTER_BITMAP_FLAG))
    }
    return copy
}
