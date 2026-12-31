package android.media

import java.nio.ByteBuffer

class ImageReader {
    val surface get() = this
    var closed = false
    lateinit var available: (ImageReader) -> Unit
    fun setOnImageAvailableListener(listener: (ImageReader) -> Unit, handler: android.os.Handler) {
        available = listener
    }
    fun acquireLatestImage() = Image()
    fun close() { closed = true }
    companion object {
        fun newInstance(w: Int, h: Int, format: Int, count: Int) = ImageReader()
    }
}

class Image : AutoCloseable {
    val width = 4
    val height = 2
    val timestamp = 123_000_000L
    class Plane(val rowStride: Int, val pixelStride: Int, vararg bytes: Int) {
        val buffer = ByteBuffer.wrap(ByteArray(bytes.size) { bytes[it].toByte() })
    }
    val planes = arrayOf(
        Plane(5, 1, 16, 235, 16, 235, 0, 235, 16, 235, 16),
        Plane(4, 2, 128, 0, 128),
        Plane(4, 2, 128, 0, 128),
    )
    override fun close() {}
}
