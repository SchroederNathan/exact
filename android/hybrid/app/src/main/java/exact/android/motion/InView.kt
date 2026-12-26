package exact.android

import kotlin.math.max
import kotlin.math.min

/** Test the element and what is around it, up to the page or the dialog that holds it. */
internal inline fun SceneState.anyAbove(node: SceneNode, test: (SceneNode) -> Boolean): Boolean {
    var at: SceneNode? = node
    while (at != null) {
        if (test(at)) return true
        at = if (at.isDialogRoot) null else nodeById(at.parentId)
    }
    return false
}

/** The top left corner of the element in the window, in dp. */
internal fun SceneState.origin(node: SceneNode): FloatArray {
    var x = 0f
    var y = 0f
    anyAbove(node) {
        if (it !== node && it.isScrollable) {
            x -= it.scrollX
            y -= shownScrollY(it)
        }
        x += it.shownX + transforms.dx(it) + (columnOf(it.id)?.colX ?: 0f)
        y += it.shownY + transforms.dy(it)
        false
    }
    return floatArrayOf(x, y)
}

/** Whether the boxes that clip the element leave any of it in view. */
internal fun SceneState.isInView(node: SceneNode, x: Float, y: Float): Boolean {
    var left = x
    var top = y
    var right = x + node.shownWidth
    var bottom = y + node.shownHeight
    anyAbove(node) {
        if (it !== node && (it.isScrollable || it.clipEnabled || it.parentId == 0 || it.isDialogRoot)) {
            val (boxX, boxY) = origin(it)
            left = max(left, boxX)
            top = max(top, boxY)
            right = min(right, boxX + it.shownWidth)
            bottom = min(bottom, boxY + it.shownHeight)
        }
        false
    }
    return right - left >= 1f && bottom - top >= 1f
}
