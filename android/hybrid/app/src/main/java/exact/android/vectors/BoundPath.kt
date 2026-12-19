package exact.android

import android.graphics.Path
import java.nio.ByteBuffer
import java.nio.ByteOrder

internal const val BOUND_PATHS = true

// The drawing and its aliases share target indices. Only the part in this
// root's current EXVC state can own a live path.
internal open class PathTarget {
    var pathSite = -1
}

internal open class PathBindings {
    var pathRules: Map<Int, Path.FillType>? = null
}

internal open class PathPart {
    var outline: Path? = null
}

/** Limit the path_wire reader to one record, keeping later EXVC rows out of reach. */
internal fun ByteBuffer.readBoundPath(): ByteBuffer {
    check(remaining() >= 4) { "truncated EXVC path length" }
    val size = int
    check(size in 1..65_536 && size <= remaining()) { "invalid EXVC path length" }
    val wire = slice().order(ByteOrder.LITTLE_ENDIAN)
    wire.limit(size)
    position(position() + size)
    return wire
}

/** The record ends with the path verbs, then their coordinates (LLP 1210.000 D6.2). */
internal fun ByteBuffer.boundVerbCount(): Int {
    check(remaining() >= 2) { "truncated EXVC path verb count" }
    val count = short.toInt() and 0xFFFF
    check(count in 1..2_048 && count <= remaining() && get(position()).toInt() == 0) {
        "invalid EXVC path segments"
    }
    var at = position() + count
    check((limit() - at) % 8 == 0) { "truncated EXVC path coordinates" }
    while (at < limit()) {
        check(getFloat(at) in -100_000f..100_000f) { "EXVC path coordinate out of range" }
        at += 4
    }
    return count
}
