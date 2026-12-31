package exact.android

import android.graphics.Paint
import android.graphics.Rect
import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Before Android 12 the host gives the uniform renderer its letters one by one (LLP 1172.023.007 D16). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 30], manifest = Config.NONE)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class HostLettersTest {
    /** Each letter that the shaper names, from left to right, with the place in the text that it is from. */
    private fun letters(text: String, rtl: Boolean = false): List<Pair<String, Int>> {
        val run = ByteBuffer.wrap(Tier2Shaper().shapeRun(text, 0, text.length, "sans-serif", 16f, 400, rtl, "", false))
            .order(ByteOrder.LITTLE_ENDIAN)
        run.float
        repeat(run.int) { run.get(ByteArray(run.short.toInt())) }
        return List(run.int) {
            val number = run.int
            run.position(run.position() + 14)
            HostLetters.of(number).text to run.int
        }.filter { it.first.isNotEmpty() }
    }

    @Test fun aLetterIsAllThatIsDrawnAsOne() {
        assertEquals(listOf("o" to 0, "ffi" to 1, "c" to 4, "e" to 5), letters("office"))
        assertEquals(listOf("e\u0301" to 0, "t" to 2), letters("e\u0301t"))
        assertEquals(listOf("\ud83d\udc4d\ud83c\udffd" to 0), letters("\ud83d\udc4d\ud83c\udffd"))
    }

    @Test fun aLetterThatJoinsAnotherIsDrawnSo() {
        val (seen, lamAlef, meem) = listOf("\u0633", "\u0644\u0627", "\u0645")
        assertEquals(
            listOf(meem to 3, "\u200d$lamAlef" to 1, "$seen\u200d" to 0),
            letters(seen + lamAlef + meem, rtl = true),
        )
    }

    @Test fun aHalfLetterShowsNoVirama() {
        fun letters(text: String) = HostLetters.numbers(text, 0, floatArrayOf(5f, 0f, 6f, 0f), 400, "").map { HostLetters.of(it).text }
        val (na, da) = listOf("\u0928\u094d", "\u0926\u0940")
        assertEquals(listOf("$na\u200d", "", da, ""), letters(na + da))
        assertEquals("At the end of a word", listOf(da, "", na, ""), letters(da + na))
    }

    @Test fun theEdgesOfALetterAreWhereItIsDrawn() {
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { textSize = 100f }
        for ((letter, contours) in listOf("l" to 1, "o" to 2, "i" to 2, " " to 0)) {
            val edges = HostLetters.edges(paint, letter, 2f)
            val points = ArrayList<Pair<Float, Float>>()
            var (at, found) = 0 to 0
            while (at < edges.size) {
                val count = edges[at++].toInt()
                repeat(count) { points.add(edges[at++] to edges[at++]) }
                found++
            }
            assertEquals(letter, contours, found)
            if (contours == 0) continue
            val box = Rect().also { paint.getTextBounds(letter, 0, 1, it) }
            assertEquals(box.left / 2f, points.minOf { it.first }, 0.5f)
            assertEquals(box.top / 2f, points.minOf { it.second }, 0.5f)
            assertEquals(box.right / 2f, points.maxOf { it.first }, 0.5f)
            assertEquals(box.bottom / 2f, points.maxOf { it.second }, 0.5f)
        }
    }

    @Test fun aNumberSaysHowTheLetterLooks() {
        val looks = listOf(400 to "", 500 to "", 400 to "ja")
        val numbers = looks.map { (weight, language) -> HostLetters.numbers("a", 0, floatArrayOf(9f), weight, language)[0] }
        assertEquals(looks.map { (weight, language) -> HostLetters.Letter("a", weight, language) }, numbers.map(HostLetters::of))
        assertEquals("No letter has it", "", HostLetters.of(1 shl 20).text)
    }
}
