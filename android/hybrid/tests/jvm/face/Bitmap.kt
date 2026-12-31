package android.graphics

class Bitmap(val pixels: IntArray, val width: Int, val height: Int) {
    enum class Config { ARGB_8888 }
    companion object {
        fun createBitmap(pixels: IntArray, w: Int, h: Int, config: Config) = Bitmap(pixels, w, h)
    }
}
