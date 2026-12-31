package exact.android

import android.graphics.Paint
import android.graphics.Path
import android.graphics.PathMeasure
import android.icu.lang.UCharacter
import android.icu.lang.UCharacter.JoiningType
import android.icu.lang.UProperty

/**
 * The letters of Android 10 and 11, which do not say what glyphs their fonts have for a text (LLP 1172.023.007 D16).
 * A number stands for what they draw as one: a character with its marks, an emoji of several, or a ligature.
 */
internal object HostLetters {
    data class Letter(val text: String, val weight: Int, val language: String)

    private val numbers = HashMap<Letter, Int>()
    private val letters = arrayListOf(Letter("", 400, ""))

    /** 0, which draws nothing, once there are more than the number of a glyph can say. */
    @Synchronized
    private fun number(letter: Letter): Int {
        numbers[letter]?.let { return it }
        if (letters.size > 0xffff) return 0
        letters.add(letter)
        return (letters.size - 1).also { numbers[letter] = it }
    }

    @Synchronized
    fun of(number: Int): Letter = letters.getOrElse(number) { letters[0] }

    /** The number of each letter of a run at its first unit, which has its whole advance, and 0 at the others. */
    fun numbers(text: String, start: Int, advances: FloatArray, weight: Int, language: String): IntArray {
        val found = IntArray(advances.size)
        var from = 0
        while (from < found.size) {
            var to = from + 1
            while (to < found.size && advances[to] == 0f) to++
            found[from] = number(Letter(joined(text, start + from, start + to), weight, language))
            from = to
        }
        return found
    }

    /**
     * A letter with a joiner at each side where it joins the text around it: in Arabic, and after half a consonant of
     * Devanagari or Gujarati, which would show its virama otherwise. In other scripts that would be another letter.
     */
    private fun joined(text: String, from: Int, to: Int): String {
        val letter = text.substring(from, to)
        if (letter.last() in HALVES && to < text.length && text[to].isLetter()) return letter + JOINER
        val base = letter.codePointAt(0)
        if (base < 0x600 || joining(base) == JoiningType.NON_JOINING) return letter
        val last = before(text, to)
        val left = joinsNext(before(text, from)) && joinsBefore(joining(base))
        val right = joinsNext(last) && joinsBefore(after(text, to))
        return (if (left) JOINER else "") + letter + if (right) JOINER else ""
    }

    private fun joining(character: Int) = UCharacter.getIntPropertyValue(character, UProperty.JOINING_TYPE)

    private fun joinsNext(type: Int) =
        type == JoiningType.DUAL_JOINING || type == JoiningType.LEFT_JOINING || type == JoiningType.JOIN_CAUSING

    private fun joinsBefore(type: Int) =
        type == JoiningType.DUAL_JOINING || type == JoiningType.RIGHT_JOINING || type == JoiningType.JOIN_CAUSING

    /** How the last character before a place joins, but for marks. */
    private fun before(text: String, place: Int): Int {
        var at = place
        while (at > 0) {
            val character = text.codePointBefore(at)
            val type = joining(character)
            if (type != JoiningType.TRANSPARENT) return type
            at -= Character.charCount(character)
        }
        return JoiningType.NON_JOINING
    }

    private fun after(text: String, place: Int): Int {
        var at = place
        while (at < text.length) {
            val character = text.codePointAt(at)
            val type = joining(character)
            if (type != JoiningType.TRANSPARENT) return type
            at += Character.charCount(character)
        }
        return JoiningType.NON_JOINING
    }

    /**
     * The edges of a letter, from the pen right and down in CSS pixels: for each contour the number of its points, and
     * then those, with straight lines between them. Empty for a letter that has none, as an emoji in colours.
     */
    fun edges(paint: Paint, letter: String, density: Float): FloatArray {
        val path = Path()
        paint.getTextPath(letter, 0, letter.length, 0f, 0f, path)
        val contours = PathMeasure(path, true)
        val edges = ArrayList<Float>()
        do {
            val contour = Path()
            if (!contours.getSegment(0f, contours.length, contour, true)) continue
            // A share of the length, and a point, for each.
            val points = contour.approximate(TOLERANCE)
            edges.add((points.size / 3).toFloat())
            for (at in points.indices step 3) {
                edges.add(points[at + 1] / density)
                edges.add(points[at + 2] / density)
            }
        } while (contours.nextContour())
        return edges.toFloatArray()
    }

    private const val JOINER = "\u200d"
    private const val HALVES = "\u094d\u0acd"
    /** In device pixels. */
    private const val TOLERANCE = 0.02f
}

/** Puts the letters of a run in the place of its units, from left to right. */
internal fun lettersOf(
    text: String, start: Int, weight: Int, language: String, rtl: Boolean, advances: FloatArray, ids: IntArray, units: IntArray,
) {
    HostLetters.numbers(text, start, advances, weight, language).copyInto(ids)
    if (!rtl) return
    advances.reverse()
    ids.reverse()
    units.reverse()
}
