package exact.local.avatar

import android.graphics.Bitmap

class AvatarVideo(context: android.content.Context, val receive: (Double, FloatArray?) -> Unit) {
    fun accept(bitmap: Bitmap, timestampMs: Long) {
        check(timestampMs == 123L && bitmap.width == 2 && bitmap.height == 4)
        val black = 0xff000000.toInt()
        check(bitmap.pixels.contentEquals(intArrayOf(-1, black, black, -1, -1, black, black, -1)))
        receive(0.123, FloatArray(64).apply { this[24] = 0.6f })
    }
    fun close() = receive(0.0, null)
}
