package exact.android

import android.graphics.Bitmap
import android.graphics.Canvas
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.abs
import kotlin.math.roundToInt

// A real delta, including a zero-height marker and an optional EXBP paint extension.
private fun markerDelta(
    styles: Int? = 5,
    whole: Boolean = true,
    paint: Boolean = true,
    count: Int = 1,
    owner: Int = 7,
    generation: Int = 4,
    mounted: Int = 4,
    width: Float = 1f,
    radius: Float = 0f,
    renew: Boolean = false,
): ByteArray {
    val buf = ByteBuffer.allocate(512).order(ByteOrder.LITTLE_ENDIAN)
    buf.putLong(if (whole) 1L else 2L).putInt(1).put((if (whole) 1 else 0).toByte())
    buf.putInt(1).putInt(7).putInt(0)
    if (renew) buf.putInt(1).putInt(7) else buf.putInt(0)
    buf.putInt(1).putInt(7)
    val geometry = whole || !paint
    val mask = (if (geometry) MASK_GEOM else 0) or (if (paint) MASK_PAINT else 0)
    buf.put(mask.toByte())
    if (geometry) {
        buf.putInt(mounted).put(KIND_BOX.toByte()).put(ROLE_NONE.toByte())
        buf.putInt(0).putInt(0)
        buf.putFloat(0f).putFloat(0f).putFloat(23f).putFloat(0f).put(0.toByte())
    }
    if (paint) {
        buf.putInt(0)
        buf.putFloat(width).putFloat(0f).putFloat(0f).putFloat(0f)
        buf.putInt(0xff174a99.toInt()).putInt(0).putInt(0).putInt(0)
        repeat(4) { buf.putFloat(0f) }
    }
    repeat(4) { buf.putInt(0) }
    if (styles != null) {
        buf.put("EXBP".toByteArray()).putInt(count)
        repeat(count.coerceIn(0, 2)) {
            buf.putInt(owner).putInt(generation).putInt(styles)
            repeat(4) { buf.putFloat(radius) }
        }
    }
    return buf.array().copyOf(buf.position())
}

internal fun testBorderPatterns() {
    check(CANVAS_BORDER_PATTERNS)
    val scene = SceneState()
    scene.applyDelta(markerDelta())
    val node = scene.nodes.getValue(7)
    check(node.hasPattern() && node.height == 0f && node.borderTop == 1f)
    val stroke = BorderStroke(0)
    check(stroke.bindPattern(node) && !stroke.bindPattern(node))
    for (scale in listOf(1, 2, 3)) {
        val density = scale.toFloat()
        val bitmap = Bitmap.createBitmap(23 * scale, scale + 1, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        val w = node.width * density
        val h = node.height * density
        val right = node.layerWidth(w, density)
        val bottom = node.layerHeight(h, density)
        check(right == w && bottom == density)
        val save = canvas.saveLayerAlpha(0f, 0f, right, bottom, (0.45f * 255f).roundToInt())
        check(node.drawPattern(canvas, w, h, density))
        canvas.restoreToCount(save)
        for (x in 0 until bitmap.width) {
            val ink = x / scale % 5 < 3
            val expected = if (ink) 0x73174a99 else 0
            for (y in 0 until scale) check(bitmap.getPixel(x, y) == expected)
            check(bitmap.getPixel(x, scale) == 0)
        }
    }

    // A geometry-only refresh preserves the old style. Paint changes invalidate the row
    // even when every value in the preceding fixed paint is identical.
    val before = node.pattern
    scene.applyDelta(markerDelta(styles = null, whole = false, paint = false))
    check(node.pattern === before)
    val parent = SceneNode(9)
    scene.nodes[parent.id] = parent
    node.parentId = parent.id
    node.renderDirty = false
    parent.renderDirty = false
    scene.applyDelta(markerDelta(styles = 4, whole = false))
    check(node.hasPattern() && node.pattern !== before && node.renderDirty && parent.renderDirty)
    val dots = Bitmap.createBitmap(12, 1, Bitmap.Config.ARGB_8888)
    check(node.drawPattern(Canvas(dots), 12f, 0f, 1f))
    for (x in 0 until 12) check((dots.getPixel(x, 0) != 0) == (x % 2 == 1))
    val native = Bitmap.createBitmap(23, 1, Bitmap.Config.ARGB_8888)
    check(stroke.drawPattern(Canvas(native), 23f, 0f, 1f))
    check(native.getPixel(2, 0) != 0 && native.getPixel(3, 0) == 0)
    check(stroke.bindPattern(node))
    node.renderDirty = false
    parent.renderDirty = false
    scene.applyDelta(markerDelta(styles = null, whole = false))
    check(!node.hasPattern() && node.renderDirty && parent.renderDirty)
    check(!node.drawPattern(Canvas(), 23f, 0f, 1f))
    check(stroke.bindPattern(node) && !stroke.drawPattern(Canvas(), 23f, 0f, 1f))
    check(node.layerHeight(0f, 3f) == 0f)

    for (side in 0..3) {
        val widths = FloatArray(4) { if (it == side) 1f else 0f }
        val colors = IntArray(4) { 0xffbadbee.toInt() }
        val edge = BorderPattern(5 shl (8 * side), widths, colors, FloatArray(8))
        val horizontal = side % 2 == 0
        val bitmap = Bitmap.createBitmap(8, 8, Bitmap.Config.ARGB_8888)
        edge.draw(Canvas(bitmap), 8f, 8f, 1f)
        val offset = if (side == 0 || side == 3) 0 else 7
        for (x in 0..7) for (y in 0..7) {
            val d = if (horizontal) x else y
            val across = if (horizontal) y else x
            check((bitmap.getPixel(x, y) != 0) == (across == offset && (d < 3 || d >= 5)))
        }
        if (!horizontal) check(edge.layerWidth(0f, 3f) == 3f)
    }

    fun intervals(length: Float, width: Float, dotted: Boolean, closed: Boolean, dash: Float, gap: Float) {
        val actual = checkNotNull(borderIntervals(length, width, dotted, closed))
        check(abs(actual[0] - dash) < 0.001f && abs(actual[1] - gap) < 0.001f)
    }
    check(borderIntervals(6f, 1f, dotted = false, closed = false) == null)
    intervals(7f, 1f, false, false, 2.625f, 1.75f)
    intervals(232f, 1f, false, false, 3f, 91f / 46f)
    intervals(24f, 3f, false, false, 6f, 3f)
    intervals(90f, 3f, false, true, 6f, 3f)
    intervals(36f, 3f, true, false, 3f, 3f)
    intervals(36f, 4f, true, false, 0.01f, 7.99f)

    // Corresponding sizes and edge cases in Apple's PatternedBorderProbe.
    val collapsed = BorderBox(100f, 10f, floatArrayOf(6f, 1f, 6f, 1f), FloatArray(8) { 5f })
    check(collapsed.midTop == 3f && collapsed.midBottom == 7f)
    check(collapsed.midLeft == 0.5f && collapsed.midRight == 99.5f)
    val covered = BorderBox(10f, 40f, floatArrayOf(2f, 2f, 2f, 12f), FloatArray(8) { 5f })
    check(covered.covered(1) && !covered.covered(2))
    for (radius in listOf(20f, 100f, Float.MAX_VALUE)) {
        val box = BorderBox(100f, 40f, floatArrayOf(10f, 2f, 10f, 2f), FloatArray(8) { radius })
        check(box.outer.all { it == 20f })
    }

    fun refused(bytes: ByteArray, current: SceneState = SceneState()) {
        val error = runCatching { current.applyDelta(bytes) }.exceptionOrNull()
        check(error is IllegalStateException && error.message.orEmpty().contains("EXBP"))
    }
    refused(markerDelta(count = 0))
    refused(markerDelta(count = 2))
    refused(markerDelta(count = Int.MAX_VALUE))
    refused(markerDelta(owner = 8))
    refused(markerDelta(generation = 5))
    refused(markerDelta(styles = 0))
    refused(markerDelta(styles = 2))
    refused(markerDelta(styles = 5 shl 8))
    refused(markerDelta(width = 0f))
    refused(markerDelta(width = Float.NaN))
    refused(markerDelta(radius = -1f))
    refused(markerDelta(radius = Float.POSITIVE_INFINITY))
    refused(markerDelta().let { it.copyOf(it.size - 1) })
    refused(markerDelta(whole = false, paint = false), scene)
    for (renew in listOf(false, true)) {
        val next = SceneState()
        next.applyDelta(markerDelta())
        val mounted = if (renew) 4 else 5
        next.applyDelta(markerDelta(styles = null, whole = false, paint = false, mounted = mounted, renew = renew))
        check(!next.nodes.getValue(7).hasPattern())
    }
}
