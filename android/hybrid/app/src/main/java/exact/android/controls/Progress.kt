package exact.android

import android.graphics.Canvas
import android.graphics.Paint

internal const val PROGRESS = true

open class ProgressOwner : ControlOwner() {
    internal val rings = HashSet<SceneNode>()
}

internal fun SceneState.trackRing(node: SceneNode, mounted: Boolean) {
    if (mounted && node.kind == KIND_PROGRESS && !node.isAxValued) rings.add(node) else rings.remove(node)
}

// Recheck the viewport before replaying cached rows, including when animations resume.
internal fun SceneState.prepareRings(width: Float, height: Float, root: Int, enabled: Boolean): Boolean {
    if (!enabled || rings.isEmpty()) return false
    var active = false
    forEachRing(width, height, root) {
        markEnclosingRowDirty(it.id)
        active = true
    }
    return active
}

/** The rings that show. */
internal inline fun SceneState.forEachRing(width: Float, height: Float, root: Int, visit: (SceneNode) -> Unit) {
    for (node in rings) if (ringVisible(node, width, height, root)) visit(node)
}

internal fun Canvas.drawProgress(
    node: SceneNode, w: Float, h: Float, density: Float, paint: Paint, timeMs: Long,
) {
    val ink = node.textColor
    if (node.isAxValued) {
        val radius = minOf(h / 2f, 2f * density)
        val top = h / 2f - radius
        val bottom = h / 2f + radius
        val length = w * (node.axValue.toFloat() / AX_VALUE_MAX)
        val rtl = node.flags and FLAG_LAYOUT_RTL != 0
        val end = if (rtl) w - length else length
        paint.color = (ink and 0xffffff) or (((ink ushr 24) / 5) shl 24)
        if (length < w) drawRoundRect(0f, top, w, bottom, radius, radius, paint)
        paint.color = ink
        if (length > 0f) drawRoundRect(if (rtl) end else 0f, top, if (rtl) w else end, bottom, radius, radius, paint)
    } else {
        val diameter = minOf(w, h, 40f * density)
        val stroke = diameter / 10f
        val r = (diameter - stroke) / 2f
        paint.color = ink
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = stroke
        paint.strokeCap = Paint.Cap.ROUND
        drawArc(w / 2f - r, h / 2f - r, w / 2f + r, h / 2f + r, (timeMs % 1200) * 0.3f - 90f, 280f, false, paint)
        paint.strokeCap = Paint.Cap.BUTT
        paint.style = Paint.Style.FILL
    }
}

// Recording a cached row loses the viewport clip. Only a visible ring needs another frame.
internal fun SceneState.ringVisible(node: SceneNode, width: Float, height: Float, root: Int): Boolean {
    val diameter = minOf(node.shownWidth, node.shownHeight, 40f)
    val left = (node.shownWidth - diameter) / 2f
    val top = (node.shownHeight - diameter) / 2f
    return diameter > 0f && isInSight(node, left, top, left + diameter, top + diameter, width, height, root)
}
