package android.os

object Build {
    object VERSION { const val SDK_INT = 36 }
    object VERSION_CODES { const val S = 31 }
}

class Looper {
    var quit = false
    fun quitSafely() { quit = true }

    companion object {
        private val main = Looper()
        fun getMainLooper() = main
        fun myLooper() = main
    }
}

object SystemClock {
    var delayMs = 0L
    fun uptimeMillis() = System.nanoTime() / 1_000_000 + delayMs
    fun elapsedRealtime() = 0L
    var elapsedNs = 0L
    fun elapsedRealtimeNanos() = elapsedNs
}

class HandlerThread(name: String) {
    val looper = Looper()
    fun start() {}
}

/** Work runs at once, so that the test decides what happens when. */
class Handler(val looper: Looper) {
    companion object {
        val timers = mutableMapOf<Runnable, Long>()
        var mainQueue: MutableList<Runnable>? = null
        var pending: MutableList<Runnable>? = null
    }
    fun post(task: Runnable): Boolean {
        if (looper === Looper.getMainLooper()) mainQueue?.let { return it.add(task) }
        if (!looper.quit && looper !== Looper.getMainLooper()) pending?.let { return it.add(task) }
        if (!looper.quit) task.run()
        return !looper.quit
    }
    fun postDelayed(task: Runnable, delay: Long): Boolean {
        timers[task] = delay
        return true
    }
    fun removeCallbacks(task: Runnable) { timers.remove(task) }
}
