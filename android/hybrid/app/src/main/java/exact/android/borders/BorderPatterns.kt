package exact.android

import android.graphics.Canvas
import android.graphics.DashPathEffect
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PathMeasure
import java.nio.ByteBuffer
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.hypot

internal const val CANVAS_BORDER_PATTERNS = true
private const val EXBP = 0x50425845
// KernelBorderStyle ordinals, checked against the generated scene enum.
private const val DOTTED = 4
private const val DASHED = 5

abstract class PatternNode : RouteNode() {
    internal var pattern: BorderPattern? = null
    internal var patternStamp = 0

    internal fun hasPattern() = pattern != null
    // A divider can own a painted side even with zero content height or width.
    internal fun layerWidth(px: Float, density: Float) = pattern?.layerWidth(px, density) ?: px
    internal fun layerHeight(px: Float, density: Float) = pattern?.layerHeight(px, density) ?: px
    internal fun clearPatternStamp() { patternStamp = 0 }
    internal fun replacePattern(stamp: Int) {
        patternStamp = stamp
        pattern = null
    }
}

// Paint owns all four sides. A paint without an EXBP row retires the old pattern.
internal fun SceneState.readBorderPatterns(buf: ByteBuffer, stamp: Int) {
    if (buf.remaining() < 4 || buf.getInt(buf.position()) != EXBP) return
    buf.int
    check(buf.remaining() >= 4) { "Truncated EXBP count" }
    val count = buf.int
    check(stamp != 0 && count in 1..(buf.remaining() / 28)) { "Invalid EXBP count" }
    repeat(count) {
        val node = checkNotNull(nodes[buf.int]) { "Unknown EXBP owner" }
        check(node.generation == buf.int && node.patternStamp == stamp && !node.hasPattern()) {
            "Stale or duplicate EXBP paint"
        }
        val styles = buf.int
        val widths = floatArrayOf(node.borderTop, node.borderRight, node.borderBottom, node.borderLeft)
        val colors = intArrayOf(node.borderColorTop, node.borderColorRight, node.borderColorBottom, node.borderColorLeft)
        val radii = floatArrayOf(node.radiusTL, buf.float, node.radiusTR, buf.float, node.radiusBR, buf.float, node.radiusBL, buf.float)
        node.pattern = BorderPattern(styles, widths, colors, radii)
        markEnclosingRowDirty(node.id)
    }
}

internal fun SceneNode.drawPattern(canvas: Canvas, width: Float, height: Float, density: Float): Boolean {
    val active = pattern ?: return false
    active.draw(canvas, width, height, density)
    return true
}

// A native container outlives scene node recycling. Hold only its immutable paint inputs.
internal class BorderStroke(flags: Int) : Paint(flags) {
    private var active: BorderPattern? = null

    fun bindPattern(node: SceneNode?): Boolean {
        if (active === node?.pattern) return false
        active = node?.pattern
        return true
    }

    fun drawPattern(canvas: Canvas, width: Float, height: Float, density: Float): Boolean {
        val paint = active ?: return false
        paint.draw(canvas, width, height, density)
        return true
    }
}

// Work in layout points. Ink touches both ends of an open edge. A closed outline
// has a gap after every dash, including the last one.
internal fun borderIntervals(length: Float, width: Float, dotted: Boolean, closed: Boolean): FloatArray? {
    val round = dotted && width > 3f
    var dash = if (dotted) width else if (width >= 3f) 2 * width else 3 * width
    var gap = if (dotted || width >= 3f) width else 2 * width
    val minimum = 2 * dash + if (closed) 2 * gap else gap
    if (!round && length <= 2 * dash) return null
    if (!round && length <= minimum) {
        dash *= length / minimum
        gap *= length / minimum
    } else if (!dotted || round) {
        val count = floor((length + if (closed) 0f else gap) / (dash + gap)).coerceAtLeast(1f)
        fun space(n: Float) = (length - n * dash) / (if (closed) n else n - 1f).coerceAtLeast(1f)
        val a = space(count)
        val b = space(count + 1f)
        gap = if (b <= 0f || abs(a - gap) < abs(b - gap)) a else b
        if (round) {
            dash = 0.01f
            gap += width - dash
        }
    }
    return if (gap > 0f) floatArrayOf(dash, gap.coerceAtLeast(0.01f)) else null
}

internal class BorderPattern(
    private val styles: Int,
    private val widths: FloatArray,
    private val colors: IntArray,
    private val radii: FloatArray,
) {
    private fun style(side: Int) = styles ushr (8 * side) and 255

    init {
        check(styles != 0 && radii.all { it.isFinite() && it >= 0f }) { "Invalid EXBP corners or empty pattern" }
        for (side in 0..3) {
            val width = widths[side]
            check(width.isFinite() && width >= 0f && when (style(side)) {
                0 -> true
                DOTTED, DASHED -> width > 0f
                else -> false
            }) { "Invalid EXBP edge" }
        }
    }

    private var lastWidth = -1f
    private var lastHeight = -1f
    private var bands = emptyList<BorderBand>()

    fun layerWidth(px: Float, density: Float) = if (px == 0f) (widths[1] + widths[3]) * density else px
    fun layerHeight(px: Float, density: Float) = if (px == 0f) (widths[0] + widths[2]) * density else px

    fun draw(canvas: Canvas, wPx: Float, hPx: Float, density: Float) {
        val w = layerWidth(wPx, density) / density
        val h = layerHeight(hPx, density) / density
        if (w <= 0f || h <= 0f) return
        if (w != lastWidth || h != lastHeight) {
            bands = buildBands(w, h)
            lastWidth = w
            lastHeight = h
        }
        val save = canvas.save()
        try {
            canvas.scale(density, density, 0f, 0f)
            for (i in bands.indices) bands[i].draw(canvas)
        } finally {
            canvas.restoreToCount(save)
        }
    }

    private fun buildBands(w: Float, h: Float): List<BorderBand> {
        val curved = (0..3).any { radii[it * 2] > 0f && radii[it * 2 + 1] > 0f }
        val single = !curved && widths.count { it > 0f } == 1
        val box = if (single) null else BorderBox(w, h, widths, radii)
        val ring = box?.ring()
        val midline = if (curved) box?.midline() else null
        val perimeter = midline?.let { PathMeasure(it, true).length }
        return (0..3).mapNotNull { side ->
            val width = widths[side]
            if (width == 0f || colors[side] ushr 24 == 0 || box?.covered(side) == true) return@mapNotNull null
            val horizontal = side % 2 == 0
            val across = if (horizontal) h else w
            val length = perimeter ?: if (horizontal) w else h
            val dotted = style(side) == DOTTED
            val round = dotted && width > 3f
            val patterned = style(side) != 0
            val intervals = if (patterned) borderIntervals(length, width, dotted, curved) else null
            val offset = if (side == 0 || side == 3) 0f else across - width
            val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = colors[side] }
            // A divider has no corner joins. Use rectangles for short runs and
            // leave long or finely spaced strokes to the platform path renderer.
            if (single && !round && width <= across) {
                val dash = intervals?.get(0) ?: length
                val period = dash + (intervals?.get(1) ?: 0f)
                val runs = ceil(length / period).toInt()
                if (runs in 1..128) return@mapNotNull BorderBand { canvas ->
                    for (run in 0 until runs) {
                        val from = run * period
                        val to = (from + dash).coerceAtMost(length)
                        val a = if (dotted) length - to else from
                        val b = if (dotted) length - from else to
                        if (horizontal) canvas.drawRect(a, offset, b, offset + width, paint)
                        else canvas.drawRect(offset, a, offset + width, b, paint)
                    }
                }
            }
            val clip = box?.sideClip(side)
            val path = midline ?: Path().apply {
                val first = if (round) width / 2 else 0f
                val reverse = dotted && !round
                val a = if (reverse) length else first
                val b = if (reverse) 0f else first + length
                val center = offset + width / 2
                moveTo(if (horizontal) a else center, if (horizontal) center else a)
                lineTo(if (horizontal) b else center, if (horizontal) center else b)
            }
            if (patterned) {
                paint.style = Paint.Style.STROKE
                paint.strokeWidth = width
                if (round) paint.strokeCap = Paint.Cap.ROUND
                if (intervals != null) paint.pathEffect = DashPathEffect(intervals, 0f)
            }
            BorderBand { canvas ->
                val save = canvas.save()
                try {
                    if (clip != null) canvas.clipPath(clip) else canvas.clipRect(0f, 0f, w, h)
                    if (patterned) {
                        if (ring != null) canvas.clipPath(ring)
                        canvas.drawPath(path, paint)
                    } else {
                        canvas.drawPath(checkNotNull(ring), paint)
                    }
                } finally {
                    canvas.restoreToCount(save)
                }
            }
        }
    }
}

private fun interface BorderBand {
    fun draw(canvas: Canvas)
}

// CSS reduces all radii by a single factor. The inner and centre contours
// must be reduced again after subtracting different side widths.
private fun reduced(input: FloatArray, w: Float, h: Float): FloatArray {
    // Two finite authored radii may overflow when summed in Float.
    fun sum(i: Int, j: Int) = input[i].toDouble() + input[j]
    val x = maxOf(sum(0, 2), sum(4, 6))
    val y = maxOf(sum(1, 7), sum(3, 5))
    val scale = minOf(1.0, if (x > 0) w / x else 1.0, if (y > 0) h / y else 1.0)
    return FloatArray(8) { (input[it] * scale).toFloat() }
}

internal class BorderBox(private val w: Float, private val h: Float, widths: FloatArray, radii: FloatArray) {
    val outer = reduced(radii, w, h)
    private val left = widths[3].coerceAtMost(w)
    private val top = widths[0].coerceAtMost(h)
    private val right = widths[1].coerceAtMost(w - left)
    private val bottom = widths[2].coerceAtMost(h - top)
    private val iw = (w - left - right).coerceAtLeast(0f)
    private val ih = (h - top - bottom).coerceAtLeast(0f)
    private val inner = reduced(FloatArray(8) { i ->
        val corner = i / 2
        val side = if (i % 2 == 0) (if (corner == 0 || corner == 3) 3 else 1) else if (corner < 2) 0 else 2
        (outer[i] - widths[side]).coerceAtLeast(0f)
    }, iw, ih)

    fun covered(side: Int) = (side == 1 && right == 0f) || (side == 2 && bottom == 0f)

    fun ring() = Path().apply {
        fillType = Path.FillType.EVEN_ODD
        addRoundRect(0f, 0f, w, h, outer, Path.Direction.CW)
        if (iw > 0f && ih > 0f) addRoundRect(left, top, w - right, h - bottom, inner, Path.Direction.CW)
    }

    // Use authored widths for the stroke centre even when the inner box
    // collapses. Only the clipping bands consume the remaining side space.
    val midLeft = widths[3] / 2
    val midTop = widths[0] / 2
    val midRight = (w - widths[1] / 2).coerceAtLeast(midLeft)
    val midBottom = (h - widths[2] / 2).coerceAtLeast(midTop)

    fun midline() = Path().apply {
        val x = midLeft
        val y = midTop
        val r = midRight
        val b = midBottom
        val c = reduced(FloatArray(8) { (outer[it] + inner[it]) / 2 }, r - x, b - y)
        moveTo(x + c[0], y)
        lineTo(r - c[2], y)
        if (c[2] > 0f && c[3] > 0f) arcTo(r - 2 * c[2], y, r, y + 2 * c[3], -90f, 90f, false)
        else lineTo(r, y + c[3])
        lineTo(r, b - c[5])
        if (c[4] > 0f && c[5] > 0f) arcTo(r - 2 * c[4], b - 2 * c[5], r, b, 0f, 90f, false)
        else lineTo(r - c[4], b)
        lineTo(x + c[6], b)
        if (c[6] > 0f && c[7] > 0f) arcTo(x, b - 2 * c[7], x + 2 * c[6], b, 90f, 90f, false)
        else lineTo(x, b - c[7])
        lineTo(x, y + c[1])
        if (c[0] > 0f && c[1] > 0f) arcTo(x, y, x + 2 * c[0], y + 2 * c[1], 180f, 90f, false)
        else lineTo(x + c[0], y)
        close()
    }

    // Each corner bisects adjacent edges. Extend to the inner ellipse's chord
    // but stop before the opposite edge to avoid painting translucent bands twice.
    fun sideClip(side: Int): Path {
        val clip = Path()
        fun join(i: Int, first: Boolean) {
            val l = i == 0 || i == 3
            val t = i < 2
            val x = if (l) left else right
            val y = if (t) top else bottom
            val a = inner[2 * i]
            val b = inner[2 * i + 1]
            val divisor = x * b + y * a
            val distance = hypot(x, y)
            val pad = if (distance > 0f) 1f / distance else 0f
            var end = (if (divisor > 0f) 1f + a * b / divisor else 1f) + pad
            if (x > 0f) end = minOf(end, 1f + (iw + a - inner[2 * (i xor 1)]) / (2 * x))
            if (y > 0f) end = minOf(end, 1f + (ih + b - inner[2 * (3 - i) + 1]) / (2 * y))
            fun point(f: Float, move: Boolean) {
                val px = if (l) f * x else w - f * x
                val py = if (t) f * y else h - f * y
                if (move) clip.moveTo(px, py) else clip.lineTo(px, py)
            }
            point(if (first) -pad else end, first)
            point(if (first) end else -pad, false)
        }
        join(side, true)
        join((side + 1) % 4, false)
        clip.close()
        return clip
    }
}
