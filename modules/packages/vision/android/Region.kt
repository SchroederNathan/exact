package exact.modules.exact_vision

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapRegionDecoder
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.media.ExifInterface
import exact.android.ExactCallFailure
import java.io.FileDescriptor
import kotlin.math.ceil
import kotlin.math.floor

private fun VisionBox.clip(w: Int, h: Int): Rect {
    val left = maxOf(0.0, x)
    val top = maxOf(0.0, y)
    val right = minOf(w.toDouble(), x + width)
    val bottom = minOf(h.toDouble(), y + height)
    if (!(left < right && top < bottom)) {
        throw ExactCallFailure("invalidArgument", "Choose a nonempty crop that overlaps the upright picture.")
    }
    return Rect(floor(left).toInt(), floor(top).toInt(), ceil(right).toInt(), ceil(bottom).toInt())
}

/** Decodes the part of the upright picture that the box touches. */
@Suppress("DEPRECATION") // The one-argument overload requires Android 12.
internal fun region(fd: FileDescriptor, box: VisionBox): Bitmap {
    val orientation = ExifInterface(fd).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1)
    val decoder = BitmapRegionDecoder.newInstance(fd, false)
    try {
        val w = decoder.width
        val h = decoder.height
        if (w.toLong() * h !in 1L..128_000_000L) throw invalid()
        val side = maxOf(w, h)
        val swap = orientation in 5..8
        val width = scaled(if (swap) h else w, side)
        val height = scaled(if (swap) w else h, side)
        val crop = box.clip(width, height)

        // Map the upright edges back to the encoded picture before allocating pixels.
        val upright = Matrix().apply {
            setRotate(when (orientation) {
                3, 4 -> 180f
                5, 6 -> 90f
                7, 8 -> -90f
                else -> 0f
            })
            if (orientation in listOf(2, 4, 5, 7)) postScale(-1f, 1f)
        }
        val bounds = RectF(0f, 0f, w.toFloat(), h.toFloat())
        upright.mapRect(bounds)
        upright.postTranslate(-bounds.left, -bounds.top)
        upright.postScale(width / bounds.width(), height / bounds.height())
        upright.postTranslate(-crop.left.toFloat(), -crop.top.toFloat())
        val encoded = RectF(0f, 0f, crop.width().toFloat(), crop.height().toFloat())
        Matrix().apply {
            check(upright.invert(this))
            mapRect(encoded)
        }
        val area = Rect()
        encoded.roundOut(area)
        if (!area.intersect(0, 0, w, h)) throw invalid()
        val options = BitmapFactory.Options().apply {
            inSampleSize = Integer.highestOneBit(maxOf(1, side / 4096))
        }
        // JPEG interpolates chroma between adjacent columns. Keep the neighbours
        // while decoding so the last column has the same colour as the full photo.
        val padded = Rect(area)
        if (options.inSampleSize == 1) {
            padded.left = maxOf(0, area.left - 2)
            padded.right = minOf(w, area.right + 2)
        }
        val raw = decoder.decodeRegion(padded, options) ?: throw invalid()
        // Rounding expands the decoder input only. Keep the preview's sampling origin.
        upright.preTranslate(padded.left.toFloat(), padded.top.toFloat())
        upright.preScale(padded.width().toFloat() / raw.width, padded.height().toFloat() / raw.height)
        if (upright.isIdentity && raw.width == crop.width() && raw.height == crop.height()) return raw
        try {
            val result = Bitmap.createBitmap(crop.width(), crop.height(), Bitmap.Config.ARGB_8888)
            result.setHasAlpha(raw.hasAlpha())
            Canvas(result).drawBitmap(raw, upright, Paint(Paint.FILTER_BITMAP_FLAG))
            return result
        } finally {
            raw.recycle()
        }
    } finally {
        decoder.recycle()
    }
}
