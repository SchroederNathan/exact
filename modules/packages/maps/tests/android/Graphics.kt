package android.graphics

import android.util.DisplayMetrics
import java.io.InputStream

object Color {
    const val BLACK = -0x1000000
    const val WHITE = -1
    const val TRANSPARENT = 0
    @JvmStatic fun argb(alpha: Int, red: Int, green: Int, blue: Int) = (alpha shl 24) or (red shl 16) or (green shl 8) or blue
}

data class Insets(@JvmField val left: Int, @JvmField val top: Int, @JvmField val right: Int, @JvmField val bottom: Int) {
    companion object {
        @JvmField val NONE = Insets(0, 0, 0, 0)
        fun of(left: Int, top: Int, right: Int, bottom: Int) = Insets(left, top, right, bottom)
        fun max(a: Insets, b: Insets) =
            Insets(maxOf(a.left, b.left), maxOf(a.top, b.top), maxOf(a.right, b.right), maxOf(a.bottom, b.bottom))
    }
}

/** The screen has 320 pixels to the inch. */
class Bitmap(val width: Int, val height: Int) {
    var density = 0
    fun getScaledWidth(metrics: DisplayMetrics) = width * 320 / density
    fun getScaledHeight(metrics: DisplayMetrics) = height * 320 / density
}

object BitmapFactory {
    fun decodeStream(stream: InputStream): Bitmap? = Bitmap(stream.read(), stream.read())
}

class PointF(@JvmField val x: Float, @JvmField val y: Float)
