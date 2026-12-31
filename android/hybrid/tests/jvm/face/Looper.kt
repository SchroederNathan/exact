package android.os

class Looper {
    private val queue = ArrayDeque<Runnable>()
    private var quitting = false
    fun quitSafely() { quitting = true }
    fun post(task: Runnable): Boolean {
        if (quitting) return false
        queue.addLast(task)
        return true
    }
    fun drain() {
        while (true) (queue.removeFirstOrNull() ?: return).run()
    }

    companion object {
        private val main = Looper()
        fun getMainLooper() = main
        fun myLooper() = main
    }
}

class HandlerThread(name: String) {
    val looper = Looper.getMainLooper()
    fun start() {}
}

class Handler(val looper: Looper) {
    fun post(task: Runnable) = looper.post(task)
    fun postDelayed(task: Runnable, delay: Long): Boolean = error("unexpected timer")
    fun removeCallbacks(task: Runnable) {}
}
