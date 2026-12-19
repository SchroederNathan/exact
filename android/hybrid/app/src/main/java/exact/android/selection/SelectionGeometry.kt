package exact.android

import android.graphics.Matrix
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import android.text.Layout
import java.text.BreakIterator
import kotlin.math.roundToInt

/** Layout uses UTF-16 offsets. A dragged endpoint may not split a grapheme or cross its peer. */
internal class SelectionRange private constructor(val source: String, var start: Int, var end: Int) {
    private val graphemes = BreakIterator.getCharacterInstance().apply { setText(source) }

    fun move(first: Boolean, offset: Int) {
        if (offset !in 0..source.length) return
        val next = when {
            graphemes.isBoundary(offset) -> offset
            first -> graphemes.preceding(offset)
            else -> graphemes.following(offset)
        }
        if (first && next in 0 until end) start = next
        if (!first && next > start && next <= source.length) end = next
    }

    fun all() {
        start = 0
        end = source.length
    }

    fun selected() = source.substring(start, end)

    companion object {
        fun word(source: String, offset: Int): SelectionRange? {
            if (source.isEmpty()) return null
            val words = BreakIterator.getWordInstance().apply { setText(source) }
            val index = offset.coerceIn(0, source.lastIndex)
            val from = words.preceding(index + 1).coerceAtLeast(0)
            val to = words.following(index)
            if (to <= from || source.substring(from, to).isBlank()) return null
            return SelectionRange(source, 0, source.length).apply {
                move(true, from)
                move(false, to)
            }
        }
    }
}

/** The same local coordinates and clips as drawNode, including nested scroll and sheet roots.
 * Keep this outside RenderNode display lists so handles can move without dirtying a paragraph. */
internal class SelectionGeometry {
    private val projection = Matrix()
    private val inverse = Matrix()
    private val clip = Path()
    private val box = Path()
    private val bounds = RectF()
    private val point = FloatArray(2)
    private val chain = ArrayList<SceneNode>()
    val highlight = Path()
    val anchor = Rect()

    private fun intersect(x: Float, y: Float, w: Float, h: Float): Boolean {
        if (w <= 0f || h <= 0f) return false
        box.rewind()
        box.addRect(x, y, x + w, y + h, Path.Direction.CW)
        box.transform(projection)
        return clip.op(box, Path.Op.INTERSECT) && !clip.isEmpty
    }

    fun project(view: ExactCanvasView, scene: SceneState, leaf: SceneNode): Boolean {
        val root = view.renderRootOverride
        val d = view.resources.displayMetrics.density
        val height = view.height.toFloat()
        clip.rewind()
        clip.addRect(0f, 0f, view.width.toFloat(), height, Path.Direction.CW)
        projection.reset()
        chain.clear()
        var node = leaf
        while (true) {
            if (chain.size >= scene.nodes.size || node.id == view.hiddenReorderRowId()) return false
            chain.add(node)
            if (node.id == root || node.parentId == 0) break
            node = scene.nodes[node.parentId] ?: return false
        }
        for (i in chain.lastIndex downTo 0) {
            val n = chain[i]
            val column = scene.columnOf(n.id)
            val gt = view.gestureTransform(n.id)
            val w = n.shownWidth * d
            val h = gt.heightOr(n.shownHeight) * d
            if (n.id != root) {
                projection.preTranslate((n.shownX + scene.transforms.dx(n) + (column?.colX ?: 0f)) * d,
                    (n.shownY + scene.transforms.dy(n)) * d)
            }
            if (gt != null) {
                if (gt.opacity <= 0f || gt.scale <= 0f) return false
                projection.preTranslate(gt.tx * d, gt.ty * d)
                projection.preRotate(gt.rotateDeg, w / 2, h / 2)
                projection.preScale(gt.scale, gt.scale, w / 2, h / 2)
            }
            if (column != null && !intersect(0f, 0f, column.colW * d, maxOf(h, height))) return false
            if (n.isScrollable) {
                if (!intersect(0f, 0f, w, h)) return false
                projection.preTranslate(-(n.scrollX * d).roundToInt().toFloat(), -(n.scrollY * d).roundToInt().toFloat())
            } else if (n === leaf) {
                if (!intersect(0f, 0f, w, h)) return false
            } else if (n.clipEnabled && !intersect(n.clipX * d, n.clipY * d, n.clipW * d, n.clipH * d)) {
                return false
            }
        }
        leaf.fieldStyle?.let { projection.preTranslate(it.left * d, it.top * d) }
        return projection.invert(inverse)
    }

    fun offset(layout: Layout, x: Float, y: Float, strict: Boolean): Int? {
        point[0] = x
        point[1] = y
        inverse.mapPoints(point)
        val line = layout.getLineForVertical(point[1].toInt())
        val left = layout.getLineLeft(line)
        val right = layout.getLineRight(line)
        if (strict && (point[1] < 0 || point[1] >= layout.height || point[0] !in left..right)) return null
        val at = layout.getOffsetForHorizontal(line, point[0])
        if (!strict) return at
        // Layout returns the nearest caret, including the one just after the touched glyph.
        val end = layout.getLineVisibleEnd(line)
        if (end <= layout.getLineStart(line)) return null
        val past = at > layout.getLineStart(line) &&
            (point[0] < layout.getPrimaryHorizontal(at)) != layout.isRtlCharAt(at - 1)
        return if (at >= end || past) (at - 1).coerceAtLeast(0) else at
    }

    fun mark(layout: Layout, range: SelectionRange): Boolean {
        layout.getSelectionPath(range.start, range.end, highlight)
        highlight.transform(projection)
        if (!highlight.op(clip, Path.Op.INTERSECT) || highlight.isEmpty) return false
        highlight.computeBounds(bounds, true)
        bounds.roundOut(anchor)
        return !anchor.isEmpty
    }

    /** At a soft wrap the trailing handle belongs to the previous line. */
    fun caret(layout: Layout, at: Int, leading: Boolean, out: RectF): Boolean {
        val character = if (leading) at else at - 1
        val line = layout.getLineForOffset(character)
        val rtl = layout.isRtlCharAt(character)
        val paragraphRtl = layout.getParagraphDirection(line) < 0
        val x = when {
            line != layout.getLineForOffset(at) ->
                if (paragraphRtl) layout.getLineLeft(line) else layout.getLineRight(line)
            rtl != paragraphRtl -> layout.getSecondaryHorizontal(at)
            else -> layout.getPrimaryHorizontal(at)
        }
        out.set(x, layout.getLineTop(line).toFloat(), x, layout.getLineBottom(line).toFloat())
        projection.mapRect(out)
        return rtl
    }

    fun visible(caret: RectF): Boolean {
        box.rewind()
        box.addRect(caret.left - 1, caret.bottom - 1, caret.left + 1, caret.bottom + 1, Path.Direction.CW)
        return box.op(clip, Path.Op.INTERSECT) && !box.isEmpty
    }
}
