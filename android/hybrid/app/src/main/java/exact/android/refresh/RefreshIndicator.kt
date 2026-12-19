package exact.android

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.view.animation.PathInterpolator
import kotlin.math.exp

// Material 3 PullToRefreshBox, expressed in density-independent finger travel.
// The 40 dp indicator moves at half speed, up to 80 dp and then with tension.
internal const val REFRESH_DRAG_DP = 160f
private const val SETTLE_MS = 300L
private const val CYCLE_MS = 1332L

private fun tension(over: Float): Float {
    val x = over.coerceIn(0f, 2f)
    return x - x * x / 4f
}

internal class RefreshIndicator {
    var fraction = 0f
        private set
    var pulling = false
        private set
    var spinStart = -1L
        private set
    private var target = 0f
    private var start = -1L
    private var from = 0f

    fun pull(distance: Float) {
        val progress = distance / REFRESH_DRAG_DP
        fraction = if (progress < 1f) progress else 1f + tension(progress - 1f)
        pulling = distance > 0f
        spinStart = -1L
        start = -1L
        target = 0f
    }

    fun release() {
        pulling = false
    }

    // A critically damped spring (stiffness 1500). Re-target from the last drawn
    // position, including when a fast request ends before the first settle.
    fun sample(now: Long, busy: Boolean, animate: Boolean): Boolean {
        if (pulling && !busy) return false
        val next = if (busy) 1f else 0f
        if (next != target || (start < 0 && fraction != next)) {
            target = next
            from = fraction
            start = now
            if (busy) spinStart = now
        }
        val elapsed = now - start
        if (!animate || start < 0 || elapsed >= SETTLE_MS) {
            fraction = target
            start = -1
        } else {
            val t = elapsed * 0.03873f
            fraction = target + (from - target) * (1f + t) * exp(-t)
        }
        return animate && (start >= 0 || busy)
    }
}

// Dynamic products sample the same live palette as their canvas. Without colour
// roles use the Material 3 baseline surfaceContainerHigh and onSurfaceVariant.
abstract class RefreshTheme {
    private var sample: ((Boolean, Int) -> Int)? = null

    protected fun supplyRefreshColors(read: (Boolean, Int) -> Int) {
        sample = read
    }

    internal fun refreshGround(dark: Boolean) =
        sample?.invoke(dark, 8) ?: if (dark) 0xFF2B2930.toInt() else 0xFFECE6F0.toInt()

    internal fun refreshInk(dark: Boolean) =
        sample?.invoke(dark, 5) ?: if (dark) 0xFFCAC4D0.toInt() else 0xFF49454F.toInt()
}

internal class RefreshPainter(private val dp: Float) {
    private val ground = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        setShadowLayer(3f * dp, 0f, 1.5f * dp, 0x44000000)
    }
    private val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 2.5f * dp
    }
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val arrow = Path()
    private val ease = PathInterpolator(0.4f, 0f, 0.2f, 1f)
    private val radius = 6.75f * dp

    fun draw(
        canvas: Canvas,
        w: Float,
        h: Float,
        theme: ExactThemeState,
        dark: Boolean,
        state: RefreshIndicator,
        now: Long,
        animate: Boolean,
    ) {
        val save = canvas.save()
        canvas.clipRect(0f, 0f, w, h)
        val disc = 20f * dp
        canvas.translate(w / 2f, minOf(h, state.fraction * 80f * dp) - disc)
        ground.color = theme.refreshGround(dark)
        stroke.color = theme.refreshInk(dark)
        canvas.drawCircle(0f, 0f, disc, ground)
        if (state.spinStart >= 0L) {
            spin(canvas, now - state.spinStart, animate)
        } else {
            pull(canvas, state.fraction)
        }
        canvas.restoreToCount(save)
    }

    private fun pull(c: Canvas, fraction: Float) {
        val p = (minOf(1f, fraction) - 0.4f).coerceAtLeast(0f) * 5f / 3f
        val rotation = (-0.25f + 0.4f * p + tension(fraction - 1f)) * 0.5f
        val start = rotation * 360f
        val end = (rotation + 0.8f * p) * 360f
        stroke.alpha = if (fraction < 1f) 76 else 255
        // The shared rotation precedes the arc and the arrow's end-angle transform.
        c.rotate(rotation)
        c.drawArc(-radius, -radius, radius, radius, start, end - start, false, stroke)
        fill.color = stroke.color
        c.rotate(end)
        val half = 5f * dp * p
        arrow.rewind()
        arrow.moveTo(radius - half, stroke.strokeWidth / 2f)
        arrow.rLineTo(half * 2f, 0f)
        arrow.rLineTo(-half, half)
        arrow.close()
        c.drawPath(arrow, fill)
    }

    private fun spin(c: Canvas, elapsed: Long, animate: Boolean) {
        val t = if (animate) elapsed % (CYCLE_MS * 5) else 0L
        val phase = (t % CYCLE_MS).toFloat() / CYCLE_MS
        val head = if (animate) 290f * ease.getInterpolation(minOf(1f, phase * 2f)) else 290f
        val tail = 290f * ease.getInterpolation(maxOf(0f, phase * 2f - 1f))
        val start = (t / CYCLE_MS) * (286f + 290f) + 286f * phase + tail - 90f
        c.drawArc(-radius, -radius, radius, radius, start, maxOf(0.1f, head - tail), false, stroke)
    }
}
