package exact.android

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Typeface
import android.text.Editable
import android.text.InputFilter
import android.text.NoCopySpan
import android.text.Spanned
import android.text.TextPaint
import android.text.style.MetricAffectingSpan
import android.text.style.ReplacementSpan
import android.util.Log
import android.view.inputmethod.BaseInputConnection

internal const val MARKDOWN_FIELD = true

internal const val MARKDOWN_BIT = 1 shl 24

// The bits of a look (`src/fields/markdown.rs`). The level of a heading stands above them.
private const val BOLD = 1
private const val ITALIC = 2
private const val CODE = 4
private const val STRIKE = 8
private const val LINK = 16
private const val MARKER = 64
private const val QUOTE = 128
private const val HEADING_SHIFT = 8

internal object MarkdownNative {
    @JvmStatic external fun style(source: String, start: Int, end: Int, kinds: String?, faces: String?): IntArray?
    @JvmStatic external fun format(source: String, start: Int, end: Int, words: String): Array<String>?
}

/** The shared engine. A test without the native library answers in its place. */
internal open class MarkdownEngine {
    open fun style(source: String, start: Int, end: Int): IntArray? = MarkdownNative.style(source, start, end, null, null)
    open fun styleAtoms(source: String, start: Int, end: Int, tables: Pair<String, String>): IntArray? =
        MarkdownNative.style(source, start, end, tables.first, tables.second)

    open fun format(source: String, start: Int, end: Int, words: String): Array<String>? =
        MarkdownNative.format(source, start, end, words)
}

internal open class MarkdownHost : ToolbarHost() {
    var markdown = MarkdownEngine()
}

internal open class MarkdownBinding : ToolbarBinding() {
    /** The editor's buffer and the source that its spans were made for. */
    var styledText: Editable? = null
    var styledSource: Any? = null
    var revealedLines: IntRange? = null
}

internal data class MarkdownRow(val start: Int, val end: Int, val look: Int) {
    /** A heading or a quote. What a keyboard composes at its end belongs to it. */
    val block get() = look >= QUOTE
}

internal fun markdownRows(words: IntArray): List<MarkdownRow> =
    List(words.size / 3) { MarkdownRow(words[3 * it], words[3 * it + 1], words[3 * it + 2]) }

/**
 * The places in [held] of the rows to remove, and the rows to add. Text that the keyboard still composes
 * keeps what it has.
 */
internal fun restyle(
    held: List<MarkdownRow>, wanted: List<MarkdownRow>, composing: IntRange?,
): Pair<List<Int>, List<MarkdownRow>> {
    fun free(row: MarkdownRow) = composing == null || row.end <= composing.first || row.start > composing.last
    // Never leave a replacement span over the keyboard's composing text.
    val next = if (composing == null) wanted else wanted.filter { it.look >= 0 || free(it) }
    val missing = next.toHashSet()
    val stale = held.indices.filter { !missing.remove(held[it]) && (held[it].look < 0 || free(held[it])) }
    return stale to next.filter { it in missing && free(it) }
}

internal interface MarkdownLook : NoCopySpan {
    val look: Int
}

private const val HIDDEN = -1
private const val BULLET = -2
private const val TASK = -3
private const val CHECKED = -4
private const val BAR = -5
private const val RULE = -6

private class SyntaxSpan(override val look: Int) : ReplacementSpan(), MarkdownLook {
    override fun getSize(paint: Paint, text: CharSequence, start: Int, end: Int, fm: Paint.FontMetricsInt?): Int {
        if (fm != null) paint.getFontMetricsInt(fm)
        return when (look) {
            HIDDEN -> 0
            RULE -> (3 * paint.textSize).toInt()
            else -> paint.textSize.toInt()
        }
    }

    override fun draw(
        canvas: Canvas, text: CharSequence, start: Int, end: Int, x: Float,
        top: Int, y: Int, bottom: Int, paint: Paint,
    ) {
        if (look == HIDDEN) return
        val em = paint.textSize
        val mid = y + (paint.ascent() + paint.descent()) / 2
        val width = paint.strokeWidth
        val style = paint.style
        paint.strokeWidth = maxOf(1f, em / 12)
        when (look) {
            BULLET -> canvas.drawCircle(x + em * .35f, mid, em * .14f, paint)
            BAR -> canvas.drawLine(x + em / 4, top.toFloat(), x + em / 4, bottom.toFloat(), paint)
            RULE -> canvas.drawLine(x, mid, x + 3 * em, mid, paint)
            TASK, CHECKED -> {
                paint.style = Paint.Style.STROKE
                canvas.drawRect(x + em * .05f, mid - em * .35f, x + em * .75f, mid + em * .35f, paint)
                if (look == CHECKED) {
                    canvas.drawLine(x + em * .17f, mid, x + em * .34f, mid + em * .17f, paint)
                    canvas.drawLine(x + em * .34f, mid + em * .17f, x + em * .63f, mid - em * .17f, paint)
                }
            }
        }
        paint.strokeWidth = width
        paint.style = style
    }
}

/**
 * Draws a range of the source relative to the field's own font and ink, so a new font size or colour needs no
 * new span. It is not a `ParcelableSpan`, so the clipboard and the keyboard receive the text alone.
 */
internal class MarkdownSpan(override val look: Int) : MetricAffectingSpan(), MarkdownLook {
    override fun updateMeasureState(paint: TextPaint) {
        val level = look shr HEADING_SHIFT
        if (level > 0) paint.textSize *= maxOf(1f, 1.7f - 0.15f * level)
        val bold = if (level > 0 || look and BOLD != 0) Typeface.BOLD else 0
        val italic = if (look and ITALIC != 0) Typeface.ITALIC else 0
        val code = look and CODE != 0
        if (bold or italic == 0 && !code) return
        val style = (paint.typeface?.style ?: 0) or bold or italic
        val face = Typeface.create(if (code) Typeface.MONOSPACE else paint.typeface, style)
        // A family without the style is slanted or thickened, as `StyleSpan` does.
        val lacks = style and face.style.inv()
        if (lacks and Typeface.BOLD != 0) paint.isFakeBoldText = true
        if (lacks and Typeface.ITALIC != 0) paint.textSkewX = -0.25f
        paint.typeface = face
    }

    override fun updateDrawState(paint: TextPaint) {
        updateMeasureState(paint)
        if (look and STRIKE != 0) paint.isStrikeThruText = true
        if (look and LINK != 0) paint.isUnderlineText = true
        if (look and (MARKER or QUOTE) != 0) {
            val ink = paint.color
            paint.color = ink and 0xFFFFFF or ((ink ushr 24) * 3 / 5 shl 24)
        }
    }
}

internal fun Spanned.pillPaint(range: IntRange, ink: TextPaint): TextPaint {
    val marks = getSpans(range.first, range.last + 1, MarkdownSpan::class.java)
    if (marks.isEmpty()) return ink
    return TextPaint(ink).apply { marks.forEach { it.updateDrawState(this) } }
}

private val ExactFieldHost.FieldBinding.showsMarkdown
    get() = isMultiline && fieldHints and MARKDOWN_BIT != 0

/** Draw the Markdown of the text in the editor. Only the spans that differ change, so only their lines reflow. */
internal fun ExactFieldHost.syncMarkdown(binding: ExactFieldHost.FieldBinding) {
    val shows = binding.showsMarkdown
    if (!shows && binding.styledText == null) return
    val text = binding.view.text ?: return
    if (binding.view.inImeBatchEdit) return
    val source = if (shows) text.toString() else ""
    val a = binding.view.selectionStart
    val b = binding.view.selectionEnd
    val start = if (shows && binding.view.isFocused) minOf(a, b) else -1
    val end = if (start < 0) -1 else maxOf(a, b)
    // A move within the same lines cannot change which paragraphs the selection touches.
    // The parser excludes the carriage return from the block, even on the last line.
    fun line(at: Int) = if (source.getOrNull(at - 1) == '\r' && (at == source.length || source[at] == '\n')) {
        at
    } else source.lastIndexOf('\n', at - 1) + 1
    val lines = if (start < 0) null else line(start)..line(maxOf(start, end - 1))
    val from = BaseInputConnection.getComposingSpanStart(text)
    val tables = if (INLINE_ATOMS) scene.nodes[binding.id]?.atomTables else null
    val key = if (tables == null) source else source to tables
    if (from < 0 && binding.styledText === text && binding.styledSource == key && binding.revealedLines == lines) return
    val spans = text.getSpans(0, text.length, MarkdownLook::class.java)
    val held = spans.map { MarkdownRow(text.getSpanStart(it), text.getSpanEnd(it), it.look) }
    val wanted = if (source.isEmpty()) emptyList() else {
        val rows = if (tables == null) markdown.style(source, start, end)
            else markdown.styleAtoms(source, start, end, tables)
        markdownRows(rows ?: return)
    }
    val to = BaseInputConnection.getComposingSpanEnd(text)
    val composing = (minOf(from, to) until maxOf(from, to)).takeIf { from >= 0 && !it.isEmpty() }
    val (stale, missing) = restyle(held, wanted, composing)
    stale.forEach { text.removeSpan(spans[it]) }
    for (row in missing) {
        val flags = if (row.block) Spanned.SPAN_EXCLUSIVE_INCLUSIVE else Spanned.SPAN_EXCLUSIVE_EXCLUSIVE
        text.setSpan(if (row.look < 0) SyntaxSpan(row.look) else MarkdownSpan(row.look), row.start, row.end, flags)
    }
    // A plain field is done once its spans are gone.
    binding.revealedLines = lines
    binding.styledText = text.takeIf { shows || composing != null }
    // The end of a composition changes no text, and the composed text then needs its styles.
    binding.styledSource = key.takeIf { composing == null }
}

/** Edit the Markdown source around the selection in one step of Undo, as a toolbar does. */
internal fun ExactFieldHost.formatField(id: Int, words: String) {
    val why = format(id, words) ?: return
    Log.w("Exact", "`format` with `${words.substringBefore('\n')}` changes nothing. $why")
}

private fun ExactFieldHost.format(id: Int, words: String): String? {
    val node = scene.nodes[id]
    val binding = bindings[id]?.takeIf { it.generation == node?.generation && it.showsMarkdown }
    if (binding == null || node == null || !isSurfaceActive() || node.inert || node.isCovered ||
        node.isDisabled || node.isReadonlyField
    ) return "No Markdown field with this id is open for editing."
    val edit = binding.view
    if (waitForBatch(binding) { formatField(id, words) }) return null
    // A block moves only in the editor that already has the focus.
    if (!edit.isFocused && !words.startsWith("moveBlock")) applyFieldCommand(id, blur = false)
    if (!edit.isFocused) return "The field does not have the focus."
    binding.endComposition()
    val text = edit.text ?: return null
    val from = edit.selectionStart.coerceAtLeast(0)
    val to = edit.selectionEnd.coerceAtLeast(0)
    val (ranges, value, said) = markdown.format(text.toString(), minOf(from, to), maxOf(from, to), words) ?: return null
    if (ranges.isEmpty()) return "It does not apply to this text or selection."
    val (start, end, first, last) = ranges.split(' ').map(String::toInt)
    // Text cut to `maxlength` could leave half a marker.
    val limit = (edit.filters.lastOrNull() as? InputFilter.LengthFilter)?.max ?: Int.MAX_VALUE
    if (text.length - (end - start) + value.length > limit) return "The result is longer than the field's `maxlength`."
    // One replacement outside a batch is one step for the platform's Undo.
    val after = if (from > to) last to first else first to last
    edit.replaceFromToolbar(ToolbarStep(start, text.length, text.substring(start, end), value, Pair(from, to), after))
    edit.restoreSelection(after.first, after.second)
    if (said.isNotEmpty()) edit.announceForAccessibility(said)
    return null
}
