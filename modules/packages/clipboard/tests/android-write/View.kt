package android.view

class Window {
    val decorView = View()
}

class View {
    var viewTreeObserver = ViewTreeObserver()
    fun reattach() {
        val previous = viewTreeObserver
        previous.isAlive = false
        viewTreeObserver = ViewTreeObserver().also { it.observer = previous.observer }
    }
}

class ViewTreeObserver {
    fun interface OnWindowFocusChangeListener {
        fun onWindowFocusChanged(focus: Boolean)
    }

    var isAlive = true
    var observer: OnWindowFocusChangeListener? = null
    fun addOnWindowFocusChangeListener(value: OnWindowFocusChangeListener) {
        observer = value
    }

    fun removeOnWindowFocusChangeListener(value: OnWindowFocusChangeListener) {
        check(isAlive) { "Dead observer" }
        check(observer === value)
        observer = null
    }
}
