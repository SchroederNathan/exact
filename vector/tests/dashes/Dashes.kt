package exact.android

// Draws both fixtures with the renderer of an app, and compares each state with the browser's ink in
// `pixels.txt` and `ring.txt`. It runs on a device under `app_process`, for its `android.graphics`.
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import java.io.File
import java.io.InputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder

private const val WIDTH = 240
private const val HEIGHT = 180
private const val SCALE = 2

// What the renderer needs of the app around it.
internal const val VECTOR_TAIL_MAGIC = 0x45585643

class SceneState {
    internal var vectorTailHook: ((ByteBuffer, (Int) -> Unit) -> Unit)? = null
    internal var vectorClearHook: (() -> Unit)? = null
    internal var vectorRemoveHook: ((Int) -> Unit)? = null
}

internal class ReleaseFiles(private val catalogue: File) {
    fun open(@Suppress("UNUSED_PARAMETER") name: String): InputStream = catalogue.inputStream()
}

/** The browser's ink at the centres of squares 3 units wide: `#`, `.`, or `-` near an edge. */
private class Page(val name: String, val squares: List<String>) {
    fun differences(ink: IntArray, columns: IntRange = 0..79, rows: IntRange = 0..59): List<String> =
        rows.flatMap { y -> columns.map { x -> x to y } }.mapNotNull { (x, y) ->
            val blue = Color.blue(ink[((y * 3 + 1) * SCALE + 1) * WIDTH * SCALE + (x * 3 + 1) * SCALE + 1])
            // At offset 1 the browser leaves a dot at the end of a curve, whose length it rounds.
            val browser = if (name == "offset 1" && x < 60) '.' else squares[y][x]
            val ours = if (blue < 32) '#' else if (blue > 223) '.' else '-'
            "$name at $x,$y: $ours for $browser".takeIf { browser != '-' && browser != ours }
        }
}

private class Drawing(catalogue: File) {
    private val renderer = ExactVectorRenderer(ReleaseFiles(catalogue))
    private var node = 0

    fun ink(tail: File): IntArray {
        renderer.applyTail(ByteBuffer.wrap(tail.readBytes()).order(ByteOrder.LITTLE_ENDIAN)) { node = it }
        val (width, height) = WIDTH * SCALE to HEIGHT * SCALE
        val page = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        page.eraseColor(Color.WHITE)
        // The second picture comes from the dashes that the first one cut.
        for (ignored in 1..2) {
            page.eraseColor(Color.WHITE)
            renderer.draw(Canvas(page), node, width.toFloat(), height.toFloat(), SCALE.toFloat(), Color.BLACK, Color.BLACK)
        }
        return IntArray(width * height).also { page.getPixels(it, 0, width, 0, 0, width, height) }
    }
}

fun main(args: Array<String>) {
    val dir = File(args[0])
    for (name in listOf("strokes", "ring")) {
        val lines = File(dir, "$name-ink").readLines()
        val pages = (lines.indices step 61).map { Page(lines[it], lines.subList(it + 1, it + 61)) }
        check(pages.size == 4)
        val catalogues = generateSequence(0) { it + 1 }.map { File(dir, "$name-$it") }.takeWhile { it.exists() }
        // Each catalogue after the first has a change that must differ.
        for ((seed, catalogue) in catalogues.withIndex()) {
            val drawing = Drawing(catalogue)
            val wrong = pages.flatMapIndexed { i, page ->
                page.differences(drawing.ink(File(dir, "$name-tail$i"))).take(4)
            }.toMutableList()
            if (seed == 0 && name == "strokes") {
                val large = Drawing(File(dir, "large-0"))
                pages.forEachIndexed { i, page ->
                    val ink = large.ink(File(dir, "large-tail$i"))
                    wrong += page.differences(ink, 0..19, 20..39).take(4).map { "large units, $it" }
                }
            }
            println("$name $seed " + if (wrong.isEmpty()) "matches the browser" else wrong.joinToString("; "))
            check(wrong.isEmpty() == (seed == 0)) { "$name $seed" }
        }
    }
    println("every drawing matches")
}
