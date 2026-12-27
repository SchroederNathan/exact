package android.widget

import android.content.Context
import android.view.View
import android.view.ViewGroup

open class FrameLayout(context: Context) : ViewGroup(context) {
    class LayoutParams(width: Int, height: Int) : ViewGroup.LayoutParams(width, height) {
        companion object {
            const val MATCH_PARENT = -1
            const val WRAP_CONTENT = -2
        }
    }
}

open class TextView(context: Context) : View(context) {
    var text: CharSequence = ""
    var isSingleLine = false
    var gravity = 0
    fun setTextColor(color: Int) = Unit
    fun setTextSize(unit: Int, size: Float) = Unit
    override fun wide() = text.length * 10 + sides
}
