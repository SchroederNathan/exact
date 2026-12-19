package exact.android

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.text.Layout
import android.text.SpannableString
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextPaint
import android.text.style.LineBackgroundSpan
import android.text.style.MetricAffectingSpan
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.ceil

internal const val INLINE_PARAGRAPHS = true

internal class PlanTextMeasurer(density: Float, fonts: ExactFontRegistry?, shaper: Any?) :
    TextMeasurer(density, fonts, shaper) {
    fun measureRuns(
        text: String,
        fontSize: Float,
        fontWeight: Int,
        fontFamily: Int,
        italic: Boolean,
        lineHeight: Float,
        tabularNums: Boolean,
        spacingDp: Float,
        maxWidth: Float,
        maxLines: Int,
        out: FloatArray,
        runs: ByteArray?,
    ) {
        if (runs == null || text.isEmpty()) {
            measure(text, fontSize, fontWeight, fontFamily, italic, lineHeight, tabularNums, spacingDp, maxWidth, maxLines, out)
            return
        }
        val paint = paintFor(fontSize, fontWeight, fontFamily, italic, tabularNums, spacingDp)
        val width = if (maxWidth.isFinite()) ceil(maxWidth * density).toInt() else Int.MAX_VALUE
        measureLines(styledText(text, runs), paint, width, lineHeight, maxLines, out)
    }

    private fun styledText(text: String, runs: ByteArray): SpannableString {
        val result = SpannableString(text)
        val buf = ByteBuffer.wrap(runs).order(ByteOrder.LITTLE_ENDIAN)
        var start = 0
        while (buf.hasRemaining()) {
            val end = buf.int
            val size = buf.float
            val weight = buf.short.toInt() and 0xFFFF
            val family = buf.short.toInt() and 0xFFFF
            val italic = buf.get().toInt() != 0
            val tabular = buf.get().toInt() != 0
            val paint = paintFor(size, weight, family, italic, tabular, buf.float)
            if (end > start) result.setSpan(InlineStyle(paint), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            start = end
        }
        return result
    }
}

internal class InlineStyle(private val style: TextPaint, private val decoration: Int = 0) : MetricAffectingSpan() {
    override fun updateMeasureState(paint: TextPaint) {
        paint.textSize = style.textSize
        paint.letterSpacing = style.letterSpacing
        paint.typeface = style.typeface
        paint.fontFeatureSettings = style.fontFeatureSettings
    }

    override fun updateDrawState(paint: TextPaint) {
        updateMeasureState(paint)
        paint.color = style.color
        paint.isUnderlineText = (decoration and 1) != 0
        paint.isStrikeThruText = (decoration and 2) != 0
    }
}

/** Inline leaves have no layout boxes. The paragraph owns both their paint and their spoken text. */
internal fun SceneState.textRuns(node: SceneNode, accessible: Boolean, visit: (SceneNode) -> Unit) {
    if (node.kind != KIND_TEXT || node.isCovered || (accessible && (node.isAxHidden || node.inert))) return
    if (node.children.isEmpty()) {
        if (node.text.isNotEmpty()) visit(node)
        return
    }
    for (id in node.readingChildren) nodes[id]?.let { textRuns(it, accessible, visit) }
}

internal fun SceneState.paragraphText(node: SceneNode): String =
    if (node.children.isEmpty()) node.text
    else buildString { textRuns(node, accessible = true) { append(it.text) } }

/** Offsets are UTF-16 positions in the same string that StaticLayout shapes and copies. */
internal class InlineFill(
    private val start: Int,
    private val end: Int,
    val color: Int,
    private val ascent: Float,
    private val descent: Float,
) {
    internal inline fun fragment(
        lineStart: Int,
        visibleEnd: Int,
        baseline: Int,
        draw: (Int, Int, Float, Float) -> Unit,
    ) {
        val from = maxOf(start, lineStart)
        val to = minOf(end, visibleEnd)
        if (from < to) draw(from, to, baseline + ascent, baseline + descent)
    }
}

internal fun SceneNode.inlineFill(start: Int, ascent: Float, descent: Float): InlineFill? {
    val color = bgColor
    if ((color ushr 24) == 0 || text.isEmpty()) return null
    return InlineFill(start, start + text.length, color, ascent, descent)
}

/** Draw behind the glyphs, leaving extra line spacing clear. Only marked paragraphs carry this span. */
private class ParagraphFills : LineBackgroundSpan {
    val runs = ArrayList<InlineFill>()
    lateinit var layout: Layout
    private val ink = Paint(Paint.ANTI_ALIAS_FLAG)
    private val path = Path()
    private val selection = RectF()

    override fun drawBackground(
        canvas: Canvas, paint: Paint, left: Int, right: Int, top: Int, baseline: Int, bottom: Int,
        text: CharSequence, start: Int, end: Int, lineNumber: Int,
    ) {
        val visibleEnd = when {
            layout.getEllipsisCount(lineNumber) > 0 -> start + layout.getEllipsisStart(lineNumber)
            end > start && text[end - 1] == '\n' -> end - 1
            else -> end
        }
        for (i in runs.indices) {
            val run = runs[i]
            run.fragment(start, visibleEnd, baseline) { from, to, y0, y1 ->
                // A logical range can cover separate visual fragments in a bidi line. At a soft
                // wrap the selection path also covers the margin up to the next line.
                layout.getSelectionPath(from, to, path)
                val xMin = layout.getLineLeft(lineNumber)
                val xMax = layout.getLineRight(lineNumber)
                val yMin = maxOf(y0, top.toFloat())
                val yMax = minOf(y1, bottom.toFloat())
                ink.color = run.color
                if (path.isRect(selection)) {
                    // Paint fractional ascent and descent edges with the antialiased brush.
                    // A hard canvas clip rounds these boundaries to whole device pixels.
                    if (selection.intersect(xMin, yMin, xMax, yMax)) canvas.drawRect(selection, ink)
                } else {
                    val save = canvas.save()
                    canvas.clipRect(xMin, yMin, xMax, yMax)
                    canvas.drawPath(path, ink)
                    canvas.restoreToCount(save)
                }
            }
        }
    }
}

internal fun SceneNode.paragraphInk(inherited: Int): Int = if (hasTextColor) textColor else inherited

internal fun CanvasPrimitives.drawParagraph(canvas: Canvas, scene: SceneState, node: SceneNode, width: Float, ink: Int) {
    val color = node.paragraphInk(ink)
    var fills: ParagraphFills? = null
    val layout = obtainLayout(node, width, color) {
        val text = SpannableStringBuilder()
        scene.textRuns(node, accessible = false) { run ->
            val paint = measurer.drawPaintFor(
                run.fontSize, run.fontWeight, run.fontFamily, run.italic, run.tabularNums,
                run.paragraphInk(color),
                run.letterSpacing,
            )
            if (run.bgColor ushr 24 != 0) {
                val background = fills ?: ParagraphFills().also { fills = it }
                run.inlineFill(text.length, paint.ascent(), paint.descent())?.let { background.runs.add(it) }
            }
            text.append(node.layoutText(run.text), InlineStyle(paint, (run.textFlags shr 2) and 3), Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
        fills?.let { text.setSpan(it, 0, text.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE) }
        text
    }
    fills?.layout = layout
    layout.draw(canvas)
}
