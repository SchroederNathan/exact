package android.util

object Log {
    val lines = ArrayList<String>()
    fun i(tag: String, text: String) = lines.add(text)
    @JvmStatic fun w(tag: String, text: String, error: Throwable? = null): Int {
        lines.add(text)
        return 0
    }
}
