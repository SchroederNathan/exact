package exact.android

import android.graphics.DashPathEffect
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PathMeasure
import java.nio.ByteBuffer

internal const val BOUND_DASHES = true

/** What one part of an `svg` binds of its dashes, as the `EXVC` tail carries it. No lengths are a solid stroke. */
internal class BoundDashes(val offset: Float, val lengths: FloatArray)

internal fun readBoundDashes(buf: ByteBuffer): BoundDashes {
    check(buf.remaining() >= 8) { "truncated EXVC dash values" }
    val offset = buf.float
    val count = buf.int
    check(count >= 0 && count <= buf.remaining() / 4) {
        "truncated EXVC dashes: count=$count remaining=${buf.remaining()}"
    }
    return BoundDashes(offset, FloatArray(count) { buf.float })
}

/** The dashes of a shape in a record whose list, offset or outline comes from state. */
internal class LiveDashes(val lengths: FloatArray, val offset: Float) {
    var listBound = false
    var offsetBound = false

    /** The length of the outline in the unit of the dashes (SVG 2 §9.6.1), or 0 for user units. */
    var units = 0f

    fun bind(offset: Boolean) {
        if (offset) offsetBound = true else listBound = true
    }
}

internal fun liveDashes(lengths: FloatArray, offset: Float) = LiveDashes(lengths, offset)

/** The table that ends a record with a `pathLength` on such a shape. */
internal fun readPathLengths(record: ByteBuffer, dashes: (Int) -> LiveDashes?) {
    check(record.remaining() >= 2) { "truncated vectors.bin path lengths" }
    val count = record.short.toInt() and 0xFFFF
    check(record.remaining() >= count * 6) { "truncated vectors.bin path lengths: $count" }
    repeat(count) {
        val node = record.short.toInt() and 0xFFFF
        checkNotNull(dashes(node)) { "vectors.bin path length of a shape without live dashes: $node" }.units = record.float
    }
}

/** The cut dashes of one mounted drawing, which a new frame of its values drops. */
internal class DashCuts {
    private class Cut(val effect: DashPathEffect?, val draws: Boolean = true)

    private val cuts = HashMap<LiveDashes, Cut>()

    /** Gives [paint] the dashes as they are now. False for a stroke of too many dashes, which is not drawn. */
    fun dash(paint: Paint, dashes: LiveDashes, outline: Path, now: BoundDashes?): Boolean {
        val cut = cuts.getOrPut(dashes) { cut(dashes, outline, now) }
        paint.pathEffect = cut.effect
        return cut.draws
    }

    private fun cut(dashes: LiveDashes, outline: Path, now: BoundDashes?): Cut {
        val lengths = if (dashes.listBound) now?.lengths ?: NONE else dashes.lengths
        if (lengths.isEmpty()) return Cut(null)
        val units = dashes.units
        val length = lengthOf(outline)
        // A stroke whose dashes have no length is solid (SVG 2 §13.5.4).
        if (units > 0f && length == 0f) return Cut(null)
        val period = lengths.sum()
        val count = (if (units > 0f) units else length) / period * lengths.size
        if (!(count <= MAX_DASHES)) return Cut(null, draws = false)
        // The margin keeps rounding from starting the next dash at the very end of the outline.
        val unit = if (units > 0f) length * 1.00001f / units else 1f
        val offset = if (dashes.offsetBound) now?.offset ?: 0f else dashes.offset
        val phase = if (offset.isFinite()) offset % period else 0f
        return Cut(DashPathEffect(FloatArray(lengths.size) { lengths[it] * unit }, phase * unit))
    }

    /** `PathMeasure` flattens a curve to half a unit, so it measures an enlarged one. */
    private fun lengthOf(outline: Path): Float {
        val large = Path()
        outline.transform(Matrix().apply { setScale(LARGE, LARGE) }, large)
        val measure = PathMeasure(large, false)
        var length = 0f
        do length += measure.length while (measure.nextContour())
        return length / LARGE
    }

    private companion object {
        val NONE = FloatArray(0)
        const val LARGE = 64f

        // `RUNTIME_MAX_COMPUTED_DASHES` in `vector/src/record.rs`.
        const val MAX_DASHES = 1_000f
    }
}

internal fun dashCuts() = DashCuts()
