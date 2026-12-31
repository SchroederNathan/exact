package exact.android

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Typeface
import android.os.Looper
import android.text.Editable
import android.text.InputFilter
import android.text.SpannableStringBuilder
import android.text.SpanWatcher
import android.text.Spannable
import android.text.Spanned
import android.text.StaticLayout
import android.text.TextPaint
import android.text.style.ReplacementSpan
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.widget.FrameLayout
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowLog

/**
 * A Markdown field draws its source, and `format` edits it. The rows of `markdown-page.md` come from the
 * shared engine by way of `src/fields/markdown.rs`; for other text a small reader stands in for it.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 36], manifest = Config.NONE, qualifiers = "mdpi")
class MarkdownFieldTest {
    private val controller = Robolectric.buildActivity(Activity::class.java).setup()
    private val activity = controller.get()
    private val page = FrameLayout(activity)
    private val sent = mutableListOf<String>()
    private val field = SceneNode(1).apply {
        kind = KIND_FIELD
        flags = WRITABLE
        width = 300f
        height = 400f
        fieldHints = FieldHints(MARKDOWN, 0)
    }
    private val scene = SceneState().apply {
        roots = intArrayOf(field.id)
        nodes[field.id] = field
        editableIds.add(field.id)
    }
    private val fields = ExactFieldHost(
        activity, activity.packageName, page, scene, null,
        onDispatchText = { _, _, gen, text, _, settled ->
            sent.add(text)
            settled(gen, true, false)
        },
        onDispatchEnd = { _, _, _, _, _, _ -> }, onDispatchFocus = { _, _, _, _ -> },
    ).apply { markdown = Reader }
    private val edit get() = fields.bindings.getValue(field.id).view
    private val keyboard get() = edit.onCreateInputConnection(EditorInfo())!!

    /** Headings of the first level, and bold text between two pairs of asterisks. */
    private object Reader : MarkdownEngine() {
        override fun style(source: String, start: Int, end: Int): IntArray {
            if (source == "# Plan\r\n**bold**") return intArrayOf(0, 2, if (start in 0..6) 64 else -1)
            if (source == DRAFT) {
                fun marker(a: Int, b: Int) = if (start in a..b) 64 else -1
                val bold = marker(8, 16)
                val link = marker(18, 26)
                return intArrayOf(
                    0, 6, 256, 0, 2, marker(0, 6),
                    8, 10, bold, 10, 14, 1, 14, 16, bold,
                    18, 19, link, 19, 20, 16, 20, 26, link,
                )
            }
            if (source == PAGE) return ROWS.flatMap { row -> row.split(' ').take(3).map(String::toInt) }.toIntArray()
            val rows = mutableListOf<Int>()
            Regex("(?m)^# .*$").findAll(source).forEach { rows += listOf(it.range.first, it.range.last + 1, 256) }
            Regex("\\*\\*([^*\n]+)\\*\\*").findAll(source).forEach {
                val (start, end) = it.range.first to it.range.last + 1
                rows += listOf(start, start + 2, 64, start + 2, end - 2, 1, end - 2, end, 64)
            }
            return rows.toIntArray()
        }

        override fun format(source: String, start: Int, end: Int, words: String) = when (words) {
            "bold\n" -> arrayOf("$start $end ${start + 2} ${end + 2}", "**${source.substring(start, end)}**", "")
            "moveBlockUp\n" -> arrayOf("0 ${source.length} 0 0", "b\n\na", "Moved above a")
            else -> arrayOf("", "", "")
        }
    }

    private fun answer(text: String) {
        field.text = text
        if (page.parent == null) {
            activity.setContentView(page)
            controller.windowFocusChanged(true)
        }
        fields.sync(darkMode = false)
    }

    /** Why each `format` of [run] changed nothing, as the log says it. */
    private fun whys(run: () -> Unit): List<String> {
        ShadowLog.clear()
        run()
        return ShadowLog.getLogsForTag("Exact").map { it.msg.substringAfter("changes nothing. ") }
    }

    private fun Spanned.rows() = getSpans(0, length, MarkdownSpan::class.java)
        .map { MarkdownRow(getSpanStart(it), getSpanEnd(it), it.look) }.toSet()

    private val looper = shadowOf(Looper.getMainLooper())

    private fun rows() = edit.text!!.rows()

    private fun paint(at: Int) = TextPaint().apply {
        textSize = 20f
        color = Color.BLACK
        edit.text!!.getSpans(at, at + 1, MarkdownSpan::class.java).forEach { it.updateDrawState(this) }
    }

    @Test fun eachMarkHasItsLook() {
        answer(PAGE)
        assertEquals(ROWS.size, rows().size)
        fun at(text: String) = paint(PAGE.indexOf(text))
        assertEquals("a heading of the first level", 31f, at("Plan").textSize, 0.01f)
        assertEquals("a heading of the third level", 25f, at("Next").textSize, 0.01f)
        assertEquals(Typeface.BOLD, at("Plan").typeface.style)
        assertEquals(Typeface.BOLD, at("bold").typeface.style)
        assertEquals(Typeface.ITALIC, at("thin").typeface.style)
        assertTrue(at("old~~").isStrikeThruText && at("done").isStrikeThruText)
        for (code in listOf("code", "let x")) {
            assertEquals(Typeface.create(Typeface.MONOSPACE, Typeface.NORMAL), at(code).typeface)
        }
        assertTrue(at("a link").isUnderlineText)
        for (dim in listOf("# Plan", "**bold", "~~old", "](https", "A quote", "- [x]", "```")) {
            assertEquals(dim, 153, Color.alpha(at(dim).color))
        }
        assertEquals("plain text", 20f, at("Some").textSize, 0f)
        assertEquals(255, Color.alpha(at("Some").color))
        assertEquals("the value stays the source", PAGE, edit.text.toString())
        val copy = SpannableStringBuilder(edit.text!!, 0, edit.length())
        assertTrue("the clipboard and the keyboard get the text alone", copy.rows().isEmpty())
    }

    @Test fun anEditRestylesItsParagraphAlone() {
        val line = "Some **bold** text\n"
        answer(line.repeat(200))
        assertEquals(600, rows().size)
        val changed = mutableListOf<Int>()
        edit.text!!.setSpan(object : SpanWatcher {
            override fun onSpanAdded(text: Spannable, what: Any, start: Int, end: Int) = note(what, start)
            override fun onSpanRemoved(text: Spannable, what: Any, start: Int, end: Int) = note(what, start)
            override fun onSpanChanged(text: Spannable, what: Any, a: Int, b: Int, c: Int, d: Int) {}
            private fun note(what: Any, start: Int) {
                if (what is MarkdownSpan) changed += start / line.length
            }
        }, 0, edit.length(), Spanned.SPAN_INCLUSIVE_INCLUSIVE)
        val middle = 100 * line.length
        edit.text!!.insert(middle + 9, "e")
        assertEquals("an edit inside the bold word", emptyList<Int>(), changed)
        edit.text!!.delete(middle, middle + "Some **".length)
        assertEquals("the word is no longer bold", setOf(100), changed.toSet())
        assertEquals(597, rows().size)
        changed.clear()
        fields.sync(darkMode = true)
        assertEquals(emptyList<Int>(), changed)
    }

    @Test fun composedTextWaitsForItsEnd() {
        answer("# ")
        fields.applyFieldCommand(field.id, blur = false)
        val keyboard = keyboard
        keyboard.setComposingText("に", 1)
        assertEquals("the heading grows with the text", setOf(MarkdownRow(0, 3, 256)), rows())
        keyboard.commitText("日本", 1)
        keyboard.commitText(" **", 1)
        keyboard.setComposingText("ご**", 1)
        assertEquals("# 日本 **ご**", edit.text.toString())
        assertEquals("only the marker before the composed text", setOf(MarkdownRow(0, 10, 256), MarkdownRow(5, 7, 64)), rows())
        keyboard.finishComposingText()
        assertEquals(4, rows().size)
    }

    @Test fun composedTextGetsItsStylesWhenTheFocusLeaves() {
        answer("a ")
        fields.applyFieldCommand(field.id, blur = false)
        // The keyboard sends nothing more.
        keyboard.setComposingText("**ご**", 1)
        assertEquals(0, rows().size)
        fields.applyFieldCommand(field.id, blur = true)
        assertEquals("a **ご**", edit.text.toString())
        assertEquals(3, rows().size)
    }

    @Test fun aPlainFieldLooksForNoSpans() {
        field.fieldHints = FieldHints(0, 0)
        answer("")
        var looks = 0
        edit.setEditableFactory(object : Editable.Factory() {
            override fun newEditable(source: CharSequence) = object : SpannableStringBuilder(source) {
                override fun <T : Any?> getSpans(start: Int, end: Int, kind: Class<T>?): Array<T> {
                    if (kind != null && MarkdownLook::class.java.isAssignableFrom(kind)) looks++
                    return super.getSpans(start, end, kind)
                }
            }
        })
        answer("a ")
        fields.applyFieldCommand(field.id, blur = false)
        val keyboard = keyboard
        keyboard.setComposingText("**b", 1)
        keyboard.setComposingText("**b**", 1)
        keyboard.finishComposingText()
        assertEquals("a **b**", edit.text.toString())
        assertEquals(0, looks)
    }

    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    @Test fun replacementMarksDrawInTheirOwnSpace() {
        fields.markdown = object : MarkdownEngine() {
            override fun style(source: String, start: Int, end: Int) =
                intArrayOf(0, 1, -2, 1, 2, -3, 2, 3, -4, 3, 4, -5, 4, 5, -6)
        }
        answer("abcde")
        val text = edit.text!!
        val paint = TextPaint().apply { textSize = 24f }
        val marks = text.getSpans(0, text.length, ReplacementSpan::class.java)
        assertEquals(5, marks.size)
        val images = marks.map { span ->
            val start = text.getSpanStart(span)
            val metrics = android.graphics.Paint.FontMetricsInt()
            val width = span.getSize(paint, text, start, start + 1, metrics)
            assertEquals(paint.fontMetricsInt.ascent, metrics.ascent)
            assertEquals(paint.fontMetricsInt.descent, metrics.descent)
            assertTrue(width > 0)
            val image = Bitmap.createBitmap(width, 32, Bitmap.Config.ARGB_8888)
            span.draw(Canvas(image), text, start, start + 1, 0f, 0, 24, 32, paint)
            val pixels = IntArray(width * 32)
            image.getPixels(pixels, 0, width, 0, 0, width, 32)
            assertTrue(pixels.any { it != 0 })
            pixels.toList()
        }
        assertEquals(5, images.distinct().size)
    }

    private fun hiddenAt(at: Int): Boolean {
        val text = edit.text!!
        return text.getSpans(at, at + 1, ReplacementSpan::class.java).isNotEmpty()
    }

    @Test fun blurHidesTheActiveHeading() {
        answer(DRAFT)
        fields.applyFieldCommand(field.id, blur = false)
        edit.setSelection(3)
        assertFalse(hiddenAt(0))
        page.isFocusableInTouchMode = true
        assertTrue(page.requestFocus())
        assertFalse(edit.isFocused)
        assertTrue(hiddenAt(0))
    }

    @Test fun compositionAloneUncoversTheMarker() {
        answer(DRAFT)
        fields.applyFieldCommand(field.id, blur = false)
        edit.setSelection(3)
        assertTrue(hiddenAt(8))
        val ime = keyboard
        ime.setComposingRegion(8, 10)
        assertFalse(hiddenAt(8))
        ime.finishComposingText()
        assertTrue(hiddenAt(8))
    }

    @Test fun betweenCarriageReturnAndLineFeed() {
        answer("# Plan\r\n**bold**")
        fields.applyFieldCommand(field.id, blur = false)
        edit.setSelection(6)
        assertFalse(hiddenAt(0))
        edit.setSelection(7)
        assertTrue(hiddenAt(0))
    }

    @Test fun undoAfterRecycling() = undoAfterReset(true)
    @Test fun undoAfterReplacing() = undoAfterReset(false)

    private fun undoAfterReset(recycle: Boolean) {
        answer("a word here")
        fields.applyFieldCommand(field.id, blur = false)
        edit.setSelection(6, 2)
        fields.formatField(field.id, "bold\n")
        if (recycle) field.generation++
        answer("b word here")
        assertEquals("b word here", edit.text.toString())
        edit.setSelection(6)
        edit.text!!.replace(2, 6, "**word**")
        assertTrue(edit.onTextContextMenuItem(android.R.id.undo))
        assertEquals("b word here", edit.text.toString())
        assertEquals(6 to 6, edit.selectionStart to edit.selectionEnd)
    }

    @Test fun ordinaryEditsDiscardToolbarSelections() {
        answer("a word here")
        fields.applyFieldCommand(field.id, blur = false)
        edit.setSelection(6, 2)
        fields.formatField(field.id, "bold\n")
        edit.setSelection(edit.length())
        edit.text!!.append("x")
        edit.text!!.delete(edit.length() - 1, edit.length())
        repeat(3) { assertTrue(edit.onTextContextMenuItem(android.R.id.undo)) }
        assertEquals("a word here", edit.text.toString())
        assertEquals(6 to 6, edit.selectionStart to edit.selectionEnd)
    }

    @Test fun undoSamplesComposition() = compositionDuringHistory(false)
    @Test fun redoSamplesComposition() = compositionDuringHistory(true)

    private fun compositionDuringHistory(redo: Boolean) {
        field.fieldHints = FieldHints(MARKDOWN or (1 shl 22), 0)
        answer("a word here")
        fields.applyFieldCommand(field.id, blur = false)
        edit.setSelection(6, 2)
        fields.formatField(field.id, "bold\n")
        if (redo) assertTrue(edit.onTextContextMenuItem(android.R.id.undo))
        val binding = fields.bindings.getValue(field.id)
        keyboard.setComposingRegion(2, 6)
        assertTrue(binding.hasMark)
        assertTrue(edit.onTextContextMenuItem(if (redo) android.R.id.redo else android.R.id.undo))
        assertEquals(-1, BaseInputConnection.getComposingSpanStart(edit.text))
        assertFalse(binding.hasMark)
    }

    @Test fun formatIsOneEditAndOneUndo() {
        answer("a word here")
        fields.applyFieldCommand(field.id, blur = false)
        edit.setSelection(6, 2)
        fields.formatField(field.id, "bold\n")
        assertEquals("a **word** here", edit.text.toString())
        assertEquals("the selection keeps its direction", 8 to 4, edit.selectionStart to edit.selectionEnd)
        assertEquals(listOf("a **word** here"), sent)
        assertEquals(3, rows().size)
        assertTrue(edit.onTextContextMenuItem(android.R.id.undo))
        assertEquals("a word here", edit.text.toString())
        assertEquals(listOf("a **word** here", "a word here"), sent)
        assertEquals(6 to 2, edit.selectionStart to edit.selectionEnd)
        assertEquals(0, rows().size)
        assertTrue(edit.onTextContextMenuItem(android.R.id.redo))
        assertEquals("a **word** here", edit.text.toString())
        assertEquals(8 to 4, edit.selectionStart to edit.selectionEnd)
    }

    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    @Test fun movingBetweenParagraphsKeepsSourceOffsets() {
        val source = DRAFT
        answer(source)
        fields.applyFieldCommand(field.id, blur = false)
        val text = edit.text!!
        fun shown(at: Int, expected: String) {
            edit.setSelection(at)
            val visible = SpannableStringBuilder(source)
            for (span in text.getSpans(0, text.length, MarkdownSpan::class.java)) {
                visible.setSpan(span, text.getSpanStart(span), text.getSpanEnd(span), text.getSpanFlags(span))
            }
            val spans = text.getSpans(0, text.length, ReplacementSpan::class.java)
            for (span in spans.sortedByDescending { text.getSpanStart(it) }) {
                val start = text.getSpanStart(span)
                val end = text.getSpanEnd(span)
                assertEquals(0, span.getSize(edit.paint, text, start, end, null))
                visible.delete(start, end)
            }
            assertEquals(expected, visible.toString())
            fun layout(value: CharSequence) = StaticLayout.Builder.obtain(value, 0, value.length, edit.paint, 1000).build()
            val drawn = layout(text)
            val reference = layout(visible)
            assertEquals(reference.lineCount, drawn.lineCount)
            for (line in 0 until reference.lineCount) {
                assertEquals(reference.getLineWidth(line), drawn.getLineWidth(line), 0f)
            }
            assertEquals(at to at, edit.selectionStart to edit.selectionEnd)
            assertEquals(source, text.toString())
        }
        shown(3, "# Plan\n\nbold\n\nx")
        shown(11, "Plan\n\n**bold**\n\nx")
        shown(19, "Plan\n\nbold\n\n[x](url)")
        val ime = keyboard
        ime.beginBatchEdit()
        ime.setSelection(9, 9)
        ime.setComposingText("に", 1)
        ime.commitText("日本", 1)
        ime.endBatchEdit()
        assertEquals(source.replace("**bold", "*日本*bold"), text.toString())
        assertEquals(11, edit.selectionStart)
    }

    @Test fun preserveKeepsBackwardSelections() {
        answer("Hello world")
        fields.applyFieldCommand(field.id, blur = false)
        edit.setSelection(11, 6)
        fields.replaceRange(field.id, "**Hello**", 0, 5, 0)
        assertEquals(15 to 10, edit.selectionStart to edit.selectionEnd)
        fields.replaceRange(field.id, "x", -1, -1, 0)
        assertEquals("**Hello** x", edit.text.toString())
        assertEquals(11 to 10, edit.selectionStart to edit.selectionEnd)
    }

    @Test fun overLimitReplacementLeavesFocusAlone() {
        answer("word")
        edit.filters += InputFilter.LengthFilter(4)
        assertFalse(edit.isFocused)
        fields.replaceRange(field.id, "**word**", 0, 4, 1)
        assertFalse(edit.isFocused)
        assertEquals("word", edit.text.toString())
    }

    @Test fun overLimitReplacementLeavesCompositionAlone() {
        answer("a ")
        fields.applyFieldCommand(field.id, blur = false)
        keyboard.setComposingText("word", 1)
        edit.filters += InputFilter.LengthFilter(6)
        fields.replaceRange(field.id, "**word**", 2, 6, 1)
        assertEquals("a word", edit.text.toString())
        assertEquals(2, BaseInputConnection.getComposingSpanStart(edit.text))
    }

    @Test fun lockedFieldsIgnoreReplacement() {
        answer("word")
        for (flag in listOf(FLAG_DISABLED, FLAG_FIELD_READONLY, FLAG_COVERED, 0)) {
            field.flags = WRITABLE or flag
            field.inert = flag == 0
            fields.replaceRange(field.id, "x", 0, 4, 1)
            assertEquals("word", edit.text.toString())
        }
    }

    @Test fun passwordReplacementSkipsToolbarHistory() {
        field.flags = WRITABLE and FLAG_FIELD_MULTILINE.inv()
        field.fieldHints = FieldHints(SECURE_BIT, 0)
        answer("word")
        fields.applyFieldCommand(field.id, blur = false)
        edit.setSelection(4, 1)
        fields.replaceRange(field.id, "x", 1, 4, 1)
        assertEquals("wx", edit.text.toString())
        edit.onTextContextMenuItem(android.R.id.undo)
        assertFalse(edit.selectionStart == 4 && edit.selectionEnd == 1)
    }

    @Test fun replaceSelectionDuringComposition() {
        answer("a ")
        fields.applyFieldCommand(field.id, blur = false)
        val ime = keyboard
        ime.beginBatchEdit()
        ime.setComposingText("word", 1)
        edit.setSelection(3, 5)
        fields.replaceRange(field.id, "**or**", -1, -1, 0)
        ime.endBatchEdit()
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals("a w**or**d", edit.text.toString())
        assertEquals(3 to 9, edit.selectionStart to edit.selectionEnd)
        assertEquals(-1, BaseInputConnection.getComposingSpanStart(edit.text))
        assertTrue(edit.isFocused)
        assertTrue(edit.onTextContextMenuItem(android.R.id.undo))
        assertEquals("a word", edit.text.toString())
        assertEquals(3 to 5, edit.selectionStart to edit.selectionEnd)
    }

    @Test fun replaceUsesSourceOffsetsAndNormalizesLineBreaks() {
        answer("A😀B")
        fields.replaceRange(field.id, "a\r\nb\rc", 2, Int.MAX_VALUE, 1)
        assertEquals("Aa\nb\nc", edit.text.toString())
        assertEquals(1 to 6, edit.selectionStart to edit.selectionEnd)
        sent.clear()
        fields.replaceRange(field.id, "a\nb\nc", 1, 6, 2)
        assertEquals(1 to 1, edit.selectionStart to edit.selectionEnd)
        assertTrue(sent.isEmpty())
        fields.replaceRange(field.id, "", 1, 6, 3)
        assertEquals("A", edit.text.toString())
    }

    @Test fun replaceInWrappingInput() {
        checkInputReplacement(1 shl 19, "abcd", "X\nY", "aXYcd", 3)
    }

    @Test fun replaceWithNumericKeyboard() {
        checkInputReplacement(2 shl 3, "1234", "1,200", "11,20034", 6)
    }

    private fun checkInputReplacement(hints: Int, original: String, value: String, result: String, end: Int) {
        field.flags = WRITABLE and FLAG_FIELD_MULTILINE.inv()
        field.fieldHints = FieldHints(hints, 0)
        answer(original)
        fields.applyFieldCommand(field.id, blur = false)
        edit.setSelection(2, 1)
        fields.replaceRange(field.id, value, 1, 2, 1)
        fun checkResult() {
            assertEquals(result, edit.text.toString())
            assertEquals(1 to end, edit.selectionStart to edit.selectionEnd)
        }
        checkResult()
        assertTrue(edit.onTextContextMenuItem(android.R.id.undo))
        assertEquals(original, edit.text.toString())
        assertEquals(2 to 1, edit.selectionStart to edit.selectionEnd)
        assertTrue(edit.onTextContextMenuItem(android.R.id.redo))
        checkResult()
    }

    @Test fun replaceInPlainField() {
        field.fieldHints = FieldHints(0, 0)
        answer("Hello world")
        fields.applyFieldCommand(field.id, blur = false)
        listOf(10 to 15, 0 to 9, 0 to 0, 9 to 9).forEachIndexed { mode, expected ->
            edit.setSelection(6, 11)
            sent.clear()
            fields.replaceRange(field.id, "**Hello**", 0, 5, mode)
            assertEquals(listOf("**Hello** world"), sent)
            assertEquals(expected, edit.selectionStart to edit.selectionEnd)
            assertTrue(edit.onTextContextMenuItem(android.R.id.undo))
            assertEquals("Hello world", edit.text.toString())
            assertEquals(6 to 11, edit.selectionStart to edit.selectionEnd)
        }
    }

    @Test fun formatEndsTheWordThatAKeyboardMarks() {
        answer("a ")
        fields.applyFieldCommand(field.id, blur = false)
        keyboard.setComposingText("word", 1)
        // A replacement of the whole word would drop its mark by itself.
        edit.setSelection(3, 5)
        fields.formatField(field.id, "bold\n")
        assertEquals("a w**or**d", edit.text.toString())
        assertEquals("no marked word", -1, BaseInputConnection.getComposingSpanStart(edit.text))
        assertEquals("a w**or**d", sent.last())
    }

    @Test fun commandsAfterAFormatWaitForTheKeyboardWithIt() {
        answer("a word here")
        fields.applyFieldCommand(field.id, blur = false)
        edit.setSelection(2, 6)
        val keyboard = keyboard
        looper.idle()
        keyboard.beginBatchEdit()
        fields.inOrder(field.id) { fields.formatField(field.id, "bold\n") }
        fields.inOrder(field.id) { fields.selectRange(field.id, 0, 1) }
        fields.inOrder(field.id) { fields.formatField(field.id, "bold\n") }
        val seen = mutableListOf<String>()
        fields.inOrder(field.id) { seen += edit.text.toString() }
        repeat(3) {
            assertTrue("nothing runs while the batch is open", looper.isIdle)
            keyboard.setSelection(2, 6)
            looper.idle()
        }
        assertEquals("a word here", edit.text.toString())
        keyboard.endBatchEdit()
        looper.idle()
        assertEquals(listOf("**a** **word** here"), seen)
        fields.inOrder(field.id) { seen += "at once" }
        assertEquals("at once", seen.last())
    }

    /** Commands that wait for a batch which never ends: a `format`, one for its field and one for another element. */
    private fun waitForever(ran: MutableList<String>) {
        answer("word")
        fields.applyFieldCommand(field.id, blur = false)
        looper.idle()
        keyboard.beginBatchEdit()
        fields.inOrder(field.id) { fields.formatField(field.id, "bold\n") }
        fields.inOrder(field.id) { ran += "the field" }
        fields.inOrder(2) { ran += "another" }
        assertEquals(emptyList<String>(), ran)
        assertTrue("nothing asks for the end of the batch", looper.isIdle)
    }

    @Test fun commandsOfAFieldThatGoesAwayAreDropped() {
        val ran = mutableListOf<String>()
        scene.nodes[2] = SceneNode(2)
        waitForever(ran)
        scene.nodes.remove(field.id)
        scene.editableIds.remove(field.id)
        fields.sync(darkMode = false)
        looper.idle()
        assertEquals(listOf("another"), ran)
        fields.inOrder(2) { ran += "at once" }
        assertEquals("at once", ran.last())
    }

    @Test fun commandsOfAReplacedFieldAreDropped() {
        val ran = mutableListOf<String>()
        waitForever(ran)
        field.generation++
        answer("other")
        looper.idle()
        edit.onCreateInputConnection(EditorInfo())
        looper.idle()
        assertEquals("other", edit.text.toString())
        assertEquals(listOf("another"), ran)
    }

    @Test fun commandsOfAHostThatGoesAwayAreDropped() {
        val ran = mutableListOf<String>()
        waitForever(ran)
        fields.destroy()
        looper.idle()
        assertEquals(emptyList<String>(), ran)
    }

    @Test fun aBlockThatMovesIsSaid() {
        shadowOf(activity.getSystemService(AccessibilityManager::class.java)).setEnabled(true)
        val said = mutableListOf<String>()
        page.accessibilityDelegate = object : View.AccessibilityDelegate() {
            override fun onRequestSendAccessibilityEvent(host: ViewGroup, child: View, event: AccessibilityEvent): Boolean {
                if (event.eventType == AccessibilityEvent.TYPE_ANNOUNCEMENT) said += event.text.joinToString()
                return true
            }
        }
        answer("a\nb")
        fields.applyFieldCommand(field.id, blur = false)
        edit.filters += InputFilter.LengthFilter(3)
        assertEquals(
            listOf("The result is longer than the field's `maxlength`."), whys { fields.formatField(field.id, "moveBlockUp\n") },
        )
        assertEquals("a\nb", edit.text.toString())
        assertEquals(emptyList<String>(), said)
        edit.filters = emptyArray()
        fields.formatField(field.id, "moveBlockUp\n")
        assertEquals("b\n\na", edit.text.toString())
        assertEquals(listOf("Moved above a"), said)
    }

    @Test fun formatFocusesTheFieldButABlockMoveDoesNot() {
        answer("word")
        edit.clearFocus()
        assertEquals(listOf("The field does not have the focus."), whys { fields.formatField(field.id, "moveBlockUp\n") })
        assertFalse(edit.isFocused)
        fields.formatField(field.id, "bold\n")
        assertTrue(edit.isFocused)
        assertEquals("word****", edit.text.toString())
    }

    @Test fun formatLeavesAFieldThatItCannotEdit() {
        answer("word")
        fields.applyFieldCommand(field.id, blur = false)
        edit.setSelection(0, 4)
        fun refuses(words: String, why: String) {
            assertEquals(listOf(why), whys { fields.formatField(field.id, words) })
            assertEquals("word", edit.text.toString())
        }
        refuses("heading\n", "It does not apply to this text or selection.")
        edit.filters += InputFilter.LengthFilter(7)
        refuses("bold\n", "The result is longer than the field's `maxlength`.")
        edit.filters = emptyArray()
        field.flags = WRITABLE or FLAG_FIELD_READONLY
        fields.sync(darkMode = false)
        refuses("bold\n", "No Markdown field with this id is open for editing.")
        assertEquals(
            listOf("No Markdown field with this id is open for editing."), whys { fields.formatField(99, "bold\n") },
        )
        field.flags = WRITABLE
        field.fieldHints = FieldHints(0, 0)
        fields.sync(darkMode = false)
        refuses("bold\n", "No Markdown field with this id is open for editing.")
    }

    @Test fun markupThatTurnsOffLeavesPlainText() {
        answer("# a **b**")
        assertEquals(4, rows().size)
        field.fieldHints = FieldHints(0, 0)
        answer("# a **b**")
        assertEquals(0, rows().size)
        field.fieldHints = FieldHints(MARKDOWN, 0)
        answer("# a **c**")
        assertEquals("the app's text", 4, rows().size)
    }

    private companion object {
        const val DRAFT = "# Plan\n\n**bold**\n\n[x](url)"
        const val MARKDOWN = 1 shl 24
        const val WRITABLE = FLAG_EDITABLE or FLAG_FIELD_POLICY or FLAG_FIELD_INPUT or FLAG_FIELD_MULTILINE
        val TESTS = generateSequence(File("").absoluteFile, File::getParentFile)
            .map { File(it, "android/hybrid/tests/jvm") }.first(File::isDirectory)
        val PAGE = File(TESTS, "markdown-page.md").readText()
        val ROWS = File(TESTS, "markdown-page.rows").readLines()
    }
}
