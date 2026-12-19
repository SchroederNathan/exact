package exact.android

import android.graphics.Bitmap
import android.graphics.BlurMaskFilter
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.graphics.RectF
import java.nio.ByteBuffer
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.roundToInt
import kotlin.math.sqrt
import org.exact.scene.ShadowLayer
import org.exact.scene.ShadowWire

internal const val CANVAS_SHADOWS = true

abstract class ShadowNode : PatternNode() {
    internal var shadows: List<ShadowPaint>? = null
    internal var shadowStamp = 0L
    internal var shadowReach = -1f

    internal fun clearShadows(stamp: Long) {
        shadows = null
        shadowStamp = stamp
        invalidateShadowOverflow()
    }

    internal fun invalidateShadowOverflow() { shadowReach = -1f }
    internal fun hasShadows() = shadows != null
}

// Paint replaces the complete list. Geometry-only updates retain it.
internal fun SceneState.readBoxShadows(buf: ByteBuffer, stamp: Long) {
    if (buf.remaining() < 4 || buf.getInt(buf.position()) != ShadowWire.MAGIC_LE) return
    buf.int
    check(buf.remaining() >= 4) { "Truncated EXSH count" }
    val count = buf.int
    check(stamp != 0L && count in 1..(buf.remaining() / 13)) { "Invalid EXSH count" }
    repeat(count) {
        check(buf.remaining() >= 13) { "Truncated EXSH owner" }
        val owner = checkNotNull(nodes[buf.int]) { "Unknown EXSH owner" }
        check(owner.generation == buf.int && owner.shadowStamp == stamp && !owner.hasShadows()) {
            "Stale or duplicate EXSH paint"
        }
        val dark = buf.get().toInt()
        check(dark in 0..1 && buf.getInt(buf.position()) in 1..ShadowWire.MAX_WIRE_BYTES) { "Invalid EXSH paint" }
        val layers = checkNotNull(ShadowWire.decode(readUtf8(buf))) { "Invalid EXSH list" }
        owner.shadows = layers.map { ShadowPaint(it, dark == 1) }
        markEnclosingRowDirty(owner.id)
    }
}

// Ink outside the border box only changes paint bounds. It never changes hit testing.
// Cache the outward reach in layout points until a descendant dirties this branch.
internal fun SceneNode.shadowOverflow(scene: SceneState, depth: Int = 0): Float {
    if (shadowReach >= 0f) return shadowReach
    if (depth >= MAX_SCENE_DEPTH) return Float.POSITIVE_INFINITY
    var reach = shadows?.maxOf { it.reach } ?: 0f
    if (!clipEnabled && !isScrollable) {
        for (id in children) {
            val child = scene.nodes[id] ?: continue
            val extra = child.shadowOverflow(scene, depth + 1)
            if (extra <= 0f) continue
            val dx = maxOf(0f, -child.x, child.x + child.width - width)
            val dy = maxOf(0f, -child.y, child.y + child.height - height)
            reach = maxOf(reach, extra + maxOf(dx, dy))
        }
    }
    shadowReach = reach
    return reach
}

internal fun SceneNode.shadowIntersects(
    scene: SceneState, x: Float, y: Float, width: Float, height: Float,
    left: Float, right: Float, top: Float, bottom: Float,
): Boolean {
    val edge = shadowOverflow(scene)
    return edge > 0f && x + width + edge >= left && x - edge <= right &&
        y + height + edge >= top && y - edge <= bottom
}

internal class ShadowPaint(val layer: ShadowLayer, dark: Boolean) {
    val ink = Integer.rotateRight(if (dark) layer.darkRgba else layer.lightRgba, 8)
    val reach = if (layer.inset || ink ushr 24 == 0) 0f else
        maxOf(abs(layer.offsetX), abs(layer.offsetY)) + maxOf(layer.spread, 0f) + layer.blur * 1.5f + 1f
    private var previous: ShadowShape? = null

    fun inkAt(opacity: Float): Int {
        if (opacity >= 1f) return ink
        val alpha = ((ink ushr 24) * opacity).roundToInt().coerceIn(0, 255)
        return (ink and 0x00ffffff) or (alpha shl 24)
    }

    // A new paint also replaces the owner's corner radii and border widths.
    fun shape(node: SceneNode, w: Float, h: Float, density: Float): ShadowShape {
        val old = previous
        if (old != null && old.width == w && old.height == h && old.density == density) return old
        return ShadowShape(node, w, h, density, layer).also { previous = it }
    }
}

// The unshifted edge clips the mask. The shifted, spread-adjusted edge casts it.
// Inset shadows use the padding box and shrink the hole for a positive spread.
internal data class ShadowShape(
    val width: Float, val height: Float, val density: Float,
    private val layer: ShadowLayer,
    private val tl: Float, private val tr: Float, private val br: Float, private val bl: Float,
    val clipLeft: Float, val clipTop: Float, val clipRight: Float, val clipBottom: Float,
) {
    constructor(node: SceneNode, width: Float, height: Float, density: Float, layer: ShadowLayer) : this(
        width, height, density, layer, node.radiusTL, node.radiusTR, node.radiusBR, node.radiusBL,
        if (layer.inset) node.borderLeft * density else 0f,
        if (layer.inset) node.borderTop * density else 0f,
        if (layer.inset) width - node.borderRight * density else width,
        if (layer.inset) height - node.borderBottom * density else height,
    )

    val inset = layer.inset
    val sigma = layer.blur * 0.5f * density
    private val spread = (if (inset) -layer.spread else layer.spread) * density
    val left = clipLeft + layer.offsetX * density - spread
    val top = clipTop + layer.offsetY * density - spread
    val right = clipRight + layer.offsetX * density + spread
    val bottom = clipBottom + layer.offsetY * density + spread
    val clipRadii: FloatArray
    val radii: FloatArray

    init {
        // Path.addRoundRect reduces adjacent radii together when they overlap.
        val horizontal = maxOf(tl.toDouble() + tr, bl.toDouble() + br)
        val vertical = maxOf(tl.toDouble() + bl, tr.toDouble() + br)
        val factor = minOf(density.toDouble(), width / horizontal, height / vertical)
        val corners = floatArrayOf(tl, tr, br, bl)
        val rightBorder = width - clipRight
        val bottomBorder = height - clipBottom
        val insetBy = floatArrayOf(clipLeft, clipTop, rightBorder, clipTop, rightBorder, bottomBorder, clipLeft, bottomBorder)
        clipRadii = FloatArray(8) { i ->
            ((corners[i / 2] * factor).toFloat() - insetBy[i]).coerceAtLeast(0f)
        }
        radii = FloatArray(8) {
            val radius = clipRadii[it]
            if (!inset && radius == 0f) 0f else (radius + spread).coerceAtLeast(0f)
        }
    }
}

private class ShadowMask(
    val bitmap: Bitmap, val x: Float, val y: Float, val right: Float, val bottom: Float,
) {
    companion object {
        // Hardware Canvas ignores BlurMaskFilter. Rasterize only the coverage in a
        // software layer, independently of the scheme, tint and group opacity.
        fun make(shape: ShadowShape): ShadowMask? = with(shape) {
            if (clipRight <= clipLeft || clipBottom <= clipTop) return@with null
            if (!left.isFinite() || !top.isFinite() || !right.isFinite() || !bottom.isFinite()) return@with null
            val collapsed = right <= left || bottom <= top
            if (collapsed && !inset) return@with null
            val pad = ceil(sigma * 3f) + 1f
            val x = floor((if (inset) clipLeft else left) - pad)
            val y = floor((if (inset) clipTop else top) - pad)
            val r = ceil((if (inset) clipRight else right) + pad)
            val b = ceil((if (inset) clipBottom else bottom) + pad)
            val w = r - x
            val h = b - y
            if (!w.isFinite() || !h.isFinite() || w <= 0f || h <= 0f) return@with null

            // Keep very large boxes bounded without changing their destination rectangle.
            val scale = minOf(1f, 2048f / maxOf(w, h), sqrt(1_048_576f / w / h))
            val cols = ceil(w * scale).toInt().coerceIn(1, 2048)
            val rows = ceil(h * scale).toInt().coerceIn(1, 2048)
            val sx = cols / w
            val sy = rows / h
            val bitmap = Bitmap.createBitmap(cols, rows, Bitmap.Config.ALPHA_8)
            val target = Canvas(bitmap)
            val path = Path()
            fun round(l: Float, t: Float, r: Float, b: Float, corners: FloatArray) {
                val scaled = FloatArray(8) { corners[it] * if (it % 2 == 0) sx else sy }
                path.addRoundRect((l - x) * sx, (t - y) * sy, (r - x) * sx, (b - y) * sy, scaled, Path.Direction.CW)
            }
            if (inset) {
                path.fillType = Path.FillType.EVEN_ODD
                path.addRect(0f, 0f, cols.toFloat(), rows.toFloat(), Path.Direction.CW)
            }
            if (!collapsed) round(left, top, right, bottom, radii)
            val ink = Paint(Paint.ANTI_ALIAS_FLAG)
            ink.color = -1
            // Android converts a positive mask radius to sigma as radius / sqrt(3) + 0.5.
            val blur = sigma * scale
            if (blur > 0f) {
                val radius = ((blur - 0.5f) * sqrt(3f)).coerceAtLeast(0.001f)
                ink.maskFilter = BlurMaskFilter(radius, BlurMaskFilter.Blur.NORMAL)
            }
            target.drawPath(path, ink)
            path.reset()
            path.fillType = if (inset) Path.FillType.INVERSE_WINDING else Path.FillType.WINDING
            round(clipLeft, clipTop, clipRight, clipBottom, clipRadii)
            ink.maskFilter = null
            ink.xfermode = PorterDuffXfermode(PorterDuff.Mode.CLEAR)
            target.drawPath(path, ink)
            ShadowMask(bitmap, x, y, r, b)
        }
    }
}

internal open class ShadowPainter {
    private val masks = LinkedHashMap<ShadowShape, ShadowMask>(16, 0.75f, true)
    private var bytes = 0
    private val tint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val destination = RectF()

    private fun mask(shape: ShadowShape): ShadowMask? {
        masks[shape]?.let { return it }
        val next = ShadowMask.make(shape) ?: return null
        bytes += next.bitmap.allocationByteCount
        masks[shape] = next
        while (masks.size > 32 || bytes > 4 * 1024 * 1024) {
            val entries = masks.entries.iterator()
            bytes -= entries.next().value.bitmap.allocationByteCount
            entries.remove()
        }
        return next
    }

    internal fun drawBoxShadows(
        canvas: Canvas, node: SceneNode, w: Float, h: Float, density: Float, bounds: RectF?,
        overlay: GestureController?, opacity: Float, inset: Boolean,
    ) {
        val layers = node.shadows ?: return
        val x = bounds?.left ?: 0f
        val y = bounds?.top ?: 0f
        val width = bounds?.width() ?: w
        val height = bounds?.height() ?: h
        if (width <= 0f || height <= 0f) return
        // Overlay leaves bypass the canvas opacity group. Only their shadow needs a local fade.
        val alpha = if (overlay == null) 1f else opacity * (overlay.transformFor(node.id)?.opacity ?: 1f)
        // The first authored layer of each kind paints on top.
        for (index in layers.indices.reversed()) {
            val style = layers[index]
            if (style.layer.inset != inset) continue
            val color = style.inkAt(alpha)
            if (color ushr 24 == 0) continue
            val mask = mask(style.shape(node, width, height, density)) ?: continue
            destination.set(x + mask.x, y + mask.y, x + mask.right, y + mask.bottom)
            tint.color = color
            canvas.drawBitmap(mask.bitmap, null, destination, tint)
        }
    }
}
