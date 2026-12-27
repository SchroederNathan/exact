package exact.android

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.fonts.Font
import android.os.Bundle
import android.text.StaticLayout
import android.view.ActionMode
import android.view.MenuItem
import android.view.MotionEvent
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import java.lang.reflect.Proxy

private const val PAGE = 1
private const val NOTE = 2
private const val BUTTON = 3
private const val LINK = 4
private const val FIELD = 5
private const val PARAGRAPH = 6
private const val GUIDE = 8

/** A canvas with its clipboard, the presses that it sent and what a screen reader hears. */
internal class SelectionDesk(
    val canvas: ExactCanvasView, val copied: () -> String?, val presses: List<Int>, val events: MutableList<AccessibilityEvent>,
)

private fun range(text: String, at: Int) = checkNotNull(SelectedText.word(text, at)) { "no word at $at of $text" }

private fun ranges() {
    requireHybridEquals("note", "${range("Copy this note", 12)}", "the word under the finger")
    requireHybridEquals(null, SelectedText.word("one   two", 4), "a gap between words")
    requireHybridEquals(listOf(null, null), listOf(-1, 3).map { SelectedText.word("one", it) }, "past the ends of the text")

    val accents = "un cafe\u0301 \ud83d\ude42 noir"
    range(accents, 4).run {
        requireHybridEquals("cafe\u0301", "$this", "a word with an accent of its own")
        move(false, 10)
        requireHybridEquals("cafe\u0301 \ud83d\ude42", "$this", "an end inside a character takes all of it")
        move(false, 0)
        requireHybridEquals("c", "$this", "one character stays when the end passes the start")
        all()
        move(true, accents.length)
        requireHybridEquals("r", "$this", "and when the start passes the end")
    }
    range("one two three", 5).run {
        extend(9)
        requireHybridEquals("two t", "$this", "forwards")
        extend(1)
        requireHybridEquals("ne two", "$this", "back over the word, which stays")
        check(follow("one two") && "$this" == "ne two") { "a cut behind the selection" }
        check(follow("one two and more") && "$this" == "ne two") { "more text behind the selection" }
        check(!follow("One two and more")) { "a change of what is selected" }
    }
    range("cafe", 1).run {
        check(follow("cafe\u0301") && "$this" == "cafe\u0301") { "an accent that joins the last letter" }
        extend(0)
        requireHybridEquals("cafe\u0301", "$this", "the finger goes back over it")
    }
}

/** Drives a canvas of one pixel to the dp. The note begins at 20, 100. */
private class Reader(create: (SceneState) -> SelectionDesk) {
    val scene = SceneState()
    private var time = 0L

    init {
        val shown = listOf(
            ToggleBox(PAGE, 0, listOf(0f, 0f, 400f, 700f), KIND_SCROLL, FLAG_SCROLLS, listOf(NOTE, BUTTON, FIELD, PARAGRAPH)),
            ToggleBox(NOTE, PAGE, listOf(20f, 100f, 200f, 40f), KIND_TEXT, FLAG_SELECTABLE),
            ToggleBox(BUTTON, PAGE, listOf(20f, 200f, 200f, 20f), flags = FLAG_PRESSABLE, children = listOf(LINK)),
            ToggleBox(LINK, BUTTON, listOf(0f, 0f, 200f, 20f), KIND_TEXT, FLAG_SELECTABLE),
            ToggleBox(FIELD, PAGE, listOf(20f, 125f, 200f, 30f), KIND_FIELD),
            ToggleBox(PARAGRAPH, PAGE, listOf(20f, 300f, 200f, 40f), KIND_TEXT, FLAG_SELECTABLE, listOf(7, GUIDE, 9)),
            ToggleBox(7, PARAGRAPH, listOf(0f, 0f, 0f, 0f), KIND_TEXT),
            ToggleBox(GUIDE, PARAGRAPH, listOf(0f, 0f, 0f, 0f), KIND_TEXT, FLAG_PRESSABLE),
            ToggleBox(9, PARAGRAPH, listOf(0f, 0f, 0f, 0f), KIND_TEXT),
        )
        scene.publish(1, true, shown)
        scene.nodes.getValue(PAGE).contentHeight = 2000f
        write("Copy this note")
        write("Press this", LINK)
        for ((id, words) in listOf(7 to "Read ", GUIDE to "the guide", 9 to " now")) scene.nodes.getValue(id).text = words
    }

    private val made = create(scene)
    val canvas = made.canvas
    val copied get() = made.copied()
    val presses get() = made.presses
    val selected get() = scene.selection?.range?.toString()
    val menu get() = canvas.javaClass.getField("menuForTest").get(canvas) as ActionMode?

    fun write(text: String, id: Int = NOTE) = scene.nodes.getValue(id).run {
        this.text = text
        singleLineState = 2
        layOut(200)
    }

    fun SceneNode.layOut(width: Int) {
        cachedLayout = StaticLayout.Builder.obtain(text, 0, text.length, LabelPaint(0), width).build()
        cachedLayoutWidthPx = width
    }

    fun touch(action: Int, x: Int, y: Int) {
        time += 20
        val event = MotionEvent.obtain(1L, time, action, x.toFloat(), y.toFloat(), 0)
        check(canvas.onTouchEvent(event)) { "unhandled touch $action" }
        event.recycle()
    }

    fun down(x: Int, y: Int) = touch(MotionEvent.ACTION_DOWN, x, y)
    fun move(x: Int, y: Int) = touch(MotionEvent.ACTION_MOVE, x, y)
    fun up(x: Int, y: Int) = touch(MotionEvent.ACTION_UP, x, y)
    fun rest() = (canvas.javaClass.getField("delayedForTest").get(canvas) as Runnable?)?.run()

    fun hold(x: Int, y: Int = 110) {
        down(x, y)
        rest()
        up(x, y)
    }

    /** The place that the menu keeps free, without the handles of 40 pixels below the text. */
    fun menuAt(): Rect {
        scene.drawHandles(canvas, Canvas())
        return Rect().also {
            scene.selection!!.onGetContentRect(menu!!, canvas, it)
            if (it.bottom > 0) it.bottom -= 40
        }
    }

    /** Whether the field takes a press at a place on the canvas. */
    fun field(x: Int, y: Int): Boolean {
        val root = FieldScrollLayout(canvas.context)
        val host = ExactFieldHost(
            canvas.context, "test", root, scene, canvas, { true }, null, { _, _, _, _, _, _ -> }, { _, _, _, _, _, _ -> },
            { _, _, _, _ -> }, { false },
        )
        val edit = GrowingEditText(canvas.context)
        root.addView(edit)
        edit.javaClass.getMethod("setPositionForTest", Int::class.java, Int::class.java).invoke(edit, 20, 125)
        val event = MotionEvent.obtain(1L, 1L, MotionEvent.ACTION_DOWN, x - 20f, y - 125f, 0)
        return host.FieldBinding(FIELD, edit, null).acceptDown(event)
    }

    fun choose(id: Int) {
        val item = Proxy.newProxyInstance(javaClass.classLoader, arrayOf(MenuItem::class.java)) { _, _, _ -> id }
        check(scene.selection!!.onActionItemClicked(menu!!, item as MenuItem))
    }

    /** The boxes that the canvas paints behind the letters of a text. */
    fun highlights(id: Int, shaped: Boolean): List<Rect> {
        val boxes = mutableListOf<Rect>()
        val ink = object : Canvas() {
            override fun drawPath(path: Path, paint: Paint) {
                val box = android.graphics.RectF().also { path.computeBounds(it, true) }
                boxes.add(Rect().also(box::roundOut))
            }
        }
        scene.drawHighlight(canvas, ink, scene.nodes.getValue(id), shaped)
        return boxes
    }

    fun info(id: Int = NOTE): AccessibilityNodeInfo = canvas.accessibilityNodeProvider.createAccessibilityNodeInfo(id)!!
    fun spoken(id: Int = NOTE) = info(id).let { it.textSelectionStart to it.textSelectionEnd }
    fun offered(id: Int = NOTE) = info(id).actionList.map { it.id }.filter { it in TEXT_ACTIONS }

    fun ask(action: Int, id: Int = NOTE, arguments: Bundle.() -> Unit = {}): Boolean {
        made.events.clear()
        return canvas.accessibilityNodeProvider.performAction(id, action, Bundle().apply(arguments))
    }

    fun step(action: Int, by: Int, extend: Boolean = true, id: Int = NOTE) = ask(action, id) {
        putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_MOVEMENT_GRANULARITY_INT, by)
        putBoolean(AccessibilityNodeInfo.ACTION_ARGUMENT_EXTEND_SELECTION_BOOLEAN, extend)
    }

    fun set(from: Int, to: Int) = ask(AccessibilityNodeInfo.ACTION_SET_SELECTION) {
        putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, from)
        putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, to)
    }

    fun heard(type: Int) = made.events.filter { it.eventType == type }.map { it.fromIndex to it.toIndex }

    fun expect(name: String, text: String?) = requireHybridEquals(text, selected, name)
}

private const val NEXT = AccessibilityNodeInfo.ACTION_NEXT_AT_MOVEMENT_GRANULARITY
private const val PREVIOUS = AccessibilityNodeInfo.ACTION_PREVIOUS_AT_MOVEMENT_GRANULARITY
private const val SET = AccessibilityNodeInfo.ACTION_SET_SELECTION
private const val COPY = AccessibilityNodeInfo.ACTION_COPY
private const val CHARACTER = AccessibilityNodeInfo.MOVEMENT_GRANULARITY_CHARACTER
private const val WORD = AccessibilityNodeInfo.MOVEMENT_GRANULARITY_WORD
private val TEXT_ACTIONS = listOf(SET, NEXT, PREVIOUS, COPY)

/** What the canvas paints for a paragraph with a background behind its link, without what is transparent. */
private fun Reader.layers(): List<String> {
    val paragraph = scene.nodes.getValue(PARAGRAPH)
    val layers = mutableListOf<String>()
    fun add(layer: String, paint: Paint) {
        if (paint.color ushr 24 != 0 && layer !in layers) layers.add(layer)
    }
    val target = object : Canvas() {
        override fun drawRect(left: Float, top: Float, right: Float, bottom: Float, paint: Paint) = add("ground ${left.toInt()}", paint)
        override fun drawPath(path: Path, paint: Paint) = add("highlight", paint)
        override fun drawText(text: String, x: Float, y: Float, paint: Paint) = add("letters", paint)
        override fun drawGlyphs(ids: IntArray, from: Int, places: FloatArray, at: Int, count: Int, font: Font, paint: Paint) =
            add("letters", paint)
    }
    canvas.drawNodeBody(target, paragraph, paragraph.width, paragraph.height, childrenCanCache = false)
    return layers
}

/** The highlight covers the background of a run, and the letters stand on both. */
private fun Reader.layered(shaped: Boolean) {
    scene.nodes.getValue(PARAGRAPH).run {
        textFlags = 16
        textColor = 0xff000000.toInt()
    }
    scene.nodes.getValue(GUIDE).bgColor = 0xffffff00.toInt()
    if (shaped) {
        val words = "Read the guide now"
        shape(words, words.indices.map { Glyph(it, it + 1, it * 10, 10) }, id = PARAGRAPH, drawn = true)
        val fonts = checkNotNull(scene.tier2.field("renderer")).field("fontCache")
        @Suppress("UNCHECKED_CAST")
        (fonts as MutableMap<String, Any?>)["sans-serif"] = unsafe.allocateInstance(Font::class.java)
    }
    requireHybridEquals(listOf("ground 50", "letters"), layers().sorted(), "no selection")
    hold(140, 310)
    expect("a word on a background", "guide")
    requireHybridEquals(listOf("ground 50", "highlight", "letters"), layers(), "the highlight between background and letters")
    check(scene.endSelection(canvas))
    requireHybridEquals(listOf("ground 50", "letters"), layers().sorted(), "the selection is gone")
}

/** A paragraph with a link among its runs. */
private fun Reader.runs() {
    val paragraph = scene.nodes.getValue(PARAGRAPH)
    canvas.primitives.drawParagraph(null, scene, paragraph, 200f, 0)
    down(140, 310)
    up(140, 310)
    requireHybridEquals(listOf(GUIDE), presses, "a tap opens the link")
    expect("a tap", null)
    hold(140, 310)
    expect("a long press on the link", "guide")
    requireHybridEquals(listOf(GUIDE), presses, "a long press does not open it")
    requireHybridEquals(Rect(110, 300, 160, 320), menuAt(), "the menu is beside the word")
    requireHybridEquals(listOf(Rect(90, 0, 140, 20)), highlights(PARAGRAPH, shaped = false), "the highlight is behind it")
    choose(android.R.id.selectAll)
    choose(android.R.id.copy)
    requireHybridEquals("Read the guide now", copied, "the text of all runs")
    hold(35, 310)
    expect("a long press beside the link", "Read")
    scene.nodes.getValue(9).text = " now and later"
    scene.keepSelection(canvas)
    expect("a longer last run", "Read")
    scene.nodes.getValue(7).text = "See "
    scene.keepSelection(canvas)
    expect("another first run", null)
}

private fun Reader.screenReader() {
    requireHybridEquals(listOf(SET, NEXT, PREVIOUS), offered(), "the actions of a selectable text")
    requireHybridEquals(CHARACTER or WORD, info().movementGranularities, "its steps")
    requireHybridEquals(-1 to -1, spoken(), "no selection")
    check(step(NEXT, WORD))
    expect("the first word", "Copy")
    val selected = AccessibilityEvent.TYPE_VIEW_TEXT_SELECTION_CHANGED
    val read = AccessibilityEvent.TYPE_VIEW_TEXT_TRAVERSED_AT_MOVEMENT_GRANULARITY
    requireHybridEquals(listOf(0 to 4), heard(selected), "the new selection")
    requireHybridEquals(listOf(0 to 4), heard(read), "the word to read")
    check(step(NEXT, CHARACTER))
    requireHybridEquals(0 to 5, spoken(), "one character more")
    requireHybridEquals(listOf(4 to 5), heard(read), "the character to read")
    check(step(PREVIOUS, WORD))
    expect("back over the word", null)
    requireHybridEquals(0 to 0, spoken(), "the caret stays")
    check(!step(PREVIOUS, CHARACTER)) { "a step before the text" }
    check(step(NEXT, WORD, extend = false))
    expect("a step without a selection", null)
    requireHybridEquals(4 to 4, spoken(), "the caret moves")
    check(!step(NEXT, AccessibilityNodeInfo.MOVEMENT_GRANULARITY_PAGE)) { "a step that is not offered" }

    check(set(5, 14))
    expect("a range", "this note")
    requireHybridEquals(listOf(5 to 14), heard(selected), "its event")
    requireHybridEquals(TEXT_ACTIONS, offered(), "a selection can be copied")
    check(!set(5, 15) && !set(6, 5)) { "a range outside the text" }
    requireHybridEquals(listOf(Rect(50, 0, 140, 20)), highlights(NOTE, shaped = false), "the same highlight")
    check(ask(COPY))
    requireHybridEquals("this note", copied, "the text that is copied")
    expect("nothing after the copy", null)
    check(!ask(COPY)) { "a copy without a selection" }

    check(set(14, 14) && step(PREVIOUS, WORD) && step(PREVIOUS, WORD))
    requireHybridEquals(14 to 5, spoken(), "backwards")
    check(step(NEXT, WORD))
    expect("and forwards again", " note")
    hold(140)
    requireHybridEquals(10 to 14, spoken(), "a finger changes the same selection")
    check(set(-1, -1))
    expect("no range", null)

    check(step(NEXT, WORD, id = PARAGRAPH))
    expect("a word of a run", "Read")
    val runs = AccessibilityNodeInfo.ACTION_SET_SELECTION
    check(runs in offered(PARAGRAPH))
    scene.nodes.getValue(9).flags = FLAG_AX_HIDDEN
    requireHybridEquals(emptyList<Int>(), offered(PARAGRAPH), "a hidden run leaves other offsets")
    scene.nodes.getValue(NOTE).flags = 0
    requireHybridEquals(emptyList<Int>(), offered(), "another text")
}

/** A glyph for the bytes from [start] to [end], at [x]. */
private class Glyph(val start: Int, val end: Int, val x: Int, val width: Int = 8)

/** Give the note glyphs of its own, in lines of 20 px. Without [drawn], they show only their backgrounds. */
private fun Reader.shape(text: String, vararg lines: List<Glyph>, id: Int = NOTE, drawn: Boolean = false) {
    fun of(glyphs: List<Glyph>, value: (Glyph) -> Int) = IntArray(glyphs.size) { value(glyphs[it]) }
    val shown = lines.mapIndexed { at, glyphs ->
        ExglWire.DecodedLine(
            0f, at * 20f, 16f, glyphs.maxOfOrNull { it.x + it.width }?.toFloat() ?: 0f, 20f,
            listOf(
                ExglWire.GlyphRun(
                    0, 16f.toBits(), 0, 0, if (drawn) of(glyphs, Glyph::start) else intArrayOf(),
                    glyphs.flatMap { listOf(it.x.toFloat(), 0f) }.toFloatArray(), FloatArray(glyphs.size) { glyphs[it].width.toFloat() },
                    of(glyphs, Glyph::start), of(glyphs, Glyph::end),
                ),
            ),
        )
    }
    @Suppress("UNCHECKED_CAST")
    val docs = scene.tier2.field("nodeDocs") as HashMap<Int, ExglWire.DecodedDocument>
    docs[id] = ExglWire.DecodedDocument(3, shown, text, false)
}

private fun Any.field(name: String): Any? = javaClass.getDeclaredField(name).apply { isAccessible = true }.get(this)

/** Glyphs of 8 px to the letter, where the platform's are 10 px wide. */
internal fun testShapedSelection(create: (SceneState) -> SelectionDesk, shaped: Boolean) {
    fun reader(act: Reader.() -> Unit) = Reader(create).act()
    reader { shapedWords(shaped) }
    if (!shaped) return
    reader { layered(shaped = true) }
    reader { ligatures() }
    reader { breaks() }
    reader { accents() }
}

private fun Reader.shapedWords(shaped: Boolean) {
    // Two lines: "é ab", then four Hebrew letters that read from the right.
    val text = "\u00e9 ab \u05e9\u05dc\u05d5\u05dd"
    write(text)
    shape(
        text, listOf(Glyph(0, 2, 0), Glyph(2, 3, 8), Glyph(3, 4, 16), Glyph(4, 5, 24)),
        listOf(Glyph(12, 14, 0), Glyph(10, 12, 8), Glyph(8, 10, 16), Glyph(6, 8, 24)),
    )
    hold(41)
    expect("a word", "ab")
    if (!shaped) {
        requireHybridEquals(Rect(40, 100, 60, 120), menuAt(), "the platform's own glyphs")
        requireHybridEquals(emptyList<Rect>(), highlights(NOTE, shaped = true), "no other highlight")
        return
    }
    requireHybridEquals(Rect(36, 100, 52, 120), menuAt(), "the word's glyphs")
    requireHybridEquals(listOf(Rect(16, 0, 32, 20)), highlights(NOTE, shaped = true), "the highlight is behind them")
    hold(120)
    expect("a press beside the line", null)
    hold(41)
    menuAt()
    // The end hangs right of 52, 120.
    down(60, 130)
    move(14, 130)
    up(14, 130)
    expect("one character stays", "a")
    down(300, 400)
    up(300, 400)
    hold(50, 123)
    expect("a word from the right", "\u05e9\u05dc\u05d5\u05dd")
    requireHybridEquals(Rect(20, 120, 52, 140), menuAt(), "its glyphs")
    // Its end is at the left, and hangs left of 20, 140.
    down(5, 150)
    move(15, 150)
    up(15, 150)
    expect("the end moves to the right", "\u05e9\u05dc\u05d5")
    menuAt()
    // Its start is at the right.
    down(62, 150)
    move(30, 130)
    up(30, 130)
    expect("the start goes up a line", "\u00e9 ab \u05e9\u05dc\u05d5")
}

/** Several letters in one glyph share its width. */
private fun Reader.ligatures() {
    fun part(from: Int, to: Int): Rect {
        check(set(from, to))
        requireHybridEquals(1, highlights(NOTE, shaped = true).size, "one box for $from to $to")
        check(menuAt().top == 100) { "the menu stays on the screen" }
        return highlights(NOTE, shaped = true).single()
    }
    write("find")
    shape("find", listOf(Glyph(0, 2, 0, 16), Glyph(2, 3, 16), Glyph(3, 4, 24)))
    requireHybridEquals(Rect(8, 0, 16, 20), part(1, 2), "the second letter")
    requireHybridEquals(Rect(0, 0, 8, 20), part(0, 1), "the first letter")
    requireHybridEquals(Rect(8, 0, 32, 20), part(1, 4), "from the second letter on")
    check(set(0, 4))
    menuAt()
    // The start hangs left of 20, 120.
    down(10, 130)
    move(18, 130)
    up(18, 130)
    expect("a handle inside the glyph", "ind")
    write("\u0644\u0627")
    shape("\u0644\u0627", listOf(Glyph(0, 4, 0, 16)))
    requireHybridEquals(Rect(8, 0, 16, 20), part(0, 1), "the first letter from the right")
    requireHybridEquals(Rect(0, 0, 8, 20), part(1, 2), "the second letter from the right")
}

/** A line break at the start and at the end of a line has no glyph. */
private fun Reader.breaks() {
    write("\nab\n")
    shape("\nab\n", listOf(), listOf(Glyph(1, 2, 0), Glyph(2, 3, 8)))
    hold(24, 123)
    expect("the first word", "ab")
    choose(android.R.id.selectAll)
    menuAt()
    // The start hangs left of 20, 140.
    down(10, 150)
    move(18, 150)
    up(18, 150)
    expect("the start is at the first letter", "b\n")
    check(set(3, 4))
    requireHybridEquals(Rect(35, 120, 37, 140), menuAt(), "a line break alone keeps the menu beside it")
}

/** The accent is drawn left of the letter that it marks, and has no width. */
private fun Reader.accents() {
    write("ae\u0301x")
    shape("ae\u0301x", listOf(Glyph(0, 1, 0), Glyph(1, 4, 8), Glyph(1, 4, 2, 0), Glyph(4, 5, 16)))
    check(set(1, 4))
    requireHybridEquals(Rect(28, 100, 44, 120), menuAt(), "the letter with its accent")
    // The start hangs left of 28, 120.
    down(18, 130)
    move(24, 130)
    up(24, 130)
    expect("the handle was at the letter", "x")
}

/** The scene uses the node of a text that is gone for another text. */
private fun Reader.recycled() {
    check(step(NEXT, CHARACTER, extend = false))
    requireHybridEquals(1 to 1, spoken(), "the caret of the first text")
    val gone = scene.nodes.getValue(NOTE)
    fun page(revision: Long, vararg texts: Int) = scene.publish(
        revision, true, listOf(ToggleBox(PAGE, 0, listOf(0f, 0f, 400f, 700f), KIND_SCROLL, FLAG_SCROLLS, texts.toList())) +
            texts.map { ToggleBox(it, PAGE, listOf(20f, 100f, 200f, 40f), KIND_TEXT, FLAG_SELECTABLE) },
    )
    page(2)
    // The scene keeps all of the nodes that are gone, and takes the last one first.
    page(3, *IntArray(12) { 20 + it })
    val next = scene.nodes.values.single { it === gone }.id
    write("Another text", next)
    requireHybridEquals(-1 to -1, spoken(next), "no caret in the next text")
}

internal fun testTextSelection(create: (SceneState) -> SelectionDesk, playStyle: (DoubleArray?) -> Unit) {
    ranges()
    fun reader(act: Reader.() -> Unit) = Reader(create).act()
    reader { runs() }
    reader { layered(shaped = false) }
    reader { screenReader() }
    reader { recycled() }
    reader {
        hold(140)
        expect("a long press on a word", "note")
        requireHybridEquals(Rect(120, 100, 160, 120), menuAt(), "the menu is beside the word")
        write("Copy this note and this")
        scene.keepSelection(canvas)
        scene.nodes.getValue(PAGE).scrollY = 50f
        requireHybridEquals(Rect(120, 50, 160, 70), menuAt(), "the selection scrolls with its text")
        choose(android.R.id.copy)
        requireHybridEquals("note", copied, "the text that is copied")
        expect("nothing after the copy", null)
        check(!menu!!.javaClass.getMethod("isShown").invoke(menu).let { it as Boolean }) { "the menu stays" }
    }
    reader {
        down(140, 110)
        move(140, 140)
        rest()
        up(140, 140)
        expect("a drag before the word is selected", null)
        down(140, 110)
        up(140, 110)
        rest()
        expect("a short press", null)
        hold(67)
        expect("a long press between words", "this")
        hold(62)
        expect("nearer to the first", "Copy")
        hold(205)
        expect("a long press beside the line", null)
        hold(60, 210)
        expect("a text inside a button", null)
    }
    reader {
        down(140, 110)
        rest()
        move(70, 40)
        up(70, 40)
        expect("a long press that goes on", "this note")
        requireHybridEquals(0f, scene.nodes.getValue(PAGE).scrollY, "the page stays")
        menuAt()
        // The start hangs left of 70, 120.
        down(60, 130)
        move(10, 130)
        up(10, 130)
        expect("the first handle", "Copy this note")
        menuAt()
        down(170, 130)
        move(90, 130)
        up(90, 130)
        expect("the last handle", "Copy t")
        choose(android.R.id.selectAll)
        expect("all of the text", "Copy this note")
        down(300, 400)
        move(300, 340)
        up(300, 340)
        expect("a scroll beside it", "Copy this note")
        down(300, 400)
        up(300, 400)
        expect("a press beside it", null)
    }
    reader {
        hold(140)
        menuAt()
        check(!field(165, 130)) { "the field takes the press on a handle" }
        expect("a handle over a field", "note")
        check(field(60, 140))
        expect("a press in a field", null)
    }
    reader {
        scene.nodes.getValue(NOTE).motion = CanvasMotion(0, 0, 0, 0f, 0f, 1f, null, scaleY = 0.5f)
        scene.motionIds.add(NOTE)
        playStyle(doubleArrayOf(0.0, 0.0, 1.0, 0.0, 1.0, Double.NaN, 0.0, 0.0, 0.5))
        canvas.syncGesturesFromScene()
        hold(140, 112)
        expect("a word of a text at half its height", "note")
        requireHybridEquals(Rect(120, 110, 160, 120), menuAt(), "the menu is beside the lower word")
        playStyle(null)
    }
    reader {
        hold(140)
        write("One")
        requireHybridEquals(Rect(0, -2, 1, -1), menuAt(), "the menu hides before the page is told")
        scene.keepSelection(canvas)
        expect("a new text", null)
        write("Copy this note")
        scene.nodes.getValue(NOTE).run {
            // The canvas draws a single line without a layout, here at the right.
            textAlign = 2
            singleLineState = 1
            singleLineWidthPx = 140f
            layOut(141)
        }
        hold(200)
        requireHybridEquals(Rect(180, 100, 220, 120), menuAt(), "a line at the end of its box")
        expect("its last word", "note")
        check(scene.endSelection(canvas))
        expect("the page leaves", null)
    }
}
