// Generated from scene/tables/motion.json (LLP 1055 D5, P15). Do not edit directly.
package exact.android

import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Base64

internal data class MotionCurve(val x1: Double, val y1: Double, val x2: Double, val y2: Double)
internal data class MotionTranslation(val x: Float, val y: Float, val px: Float, val py: Float)
internal data class MotionStop(
    val offset: Double, val curve: MotionCurve?, val opacity: Float?,
    val translate: MotionTranslation?, val scale: Float?,
)
internal data class MotionEntry(
    val name: String, val duration: Double, val delay: Double, val iterations: Double,
    val direction: Int, val fill: Int, val paused: Boolean, val curve: MotionCurve,
    val stops: List<MotionStop>,
)
internal data class MotionLists(val enter: List<MotionEntry>, val exit: List<MotionEntry>)

// This product admits only alpha, translation and positive uniform scale.
internal object MotionWire {
    const val MAGIC = 1095456837
    private const val MAX_LIST = 8
    private const val MAX_STOPS = 32
    private const val INFINITE = 1
    private const val PAUSED = 2
    private const val OPACITY = 1
    private const val TRANSLATE = 2
    private const val SCALE = 4
    // Two lists, u16 name, fixed fields, cubic and all supported properties at every stop.
    private const val MAX_RAW = 7 + 2 * MAX_LIST * (65535 + 35 + MAX_STOPS * 47)

    fun read(source: ByteBuffer, size: Int): MotionLists {
        check(size in 4..minOf(source.remaining(), (MAX_RAW + 2) / 3 * 4) && size % 4 == 0)
        val encoded = source.slice()
        encoded.limit(size)
        val buf = Base64.getDecoder().decode(encoded).order(ByteOrder.LITTLE_ENDIAN)
        check(buf.int == MAGIC && buf.byte() == 1) { "Invalid EXKA header" }
        val enters = buf.byte()
        val exits = buf.byte()
        check(enters <= MAX_LIST && exits <= MAX_LIST)
        val lists = MotionLists(List(enters) { buf.entry(false) }, List(exits) { buf.entry(true) })
        check(!buf.hasRemaining()) { "Trailing EXKA bytes" }
        source.position(source.position() + size)
        return lists
    }

    private fun ByteBuffer.byte() = get().toInt() and 255
    private fun ByteBuffer.number() = float.also { check(it.isFinite()) }
    private fun ByteBuffer.unit() = number().also { check(it in 0f..1f) }

    private fun ByteBuffer.curve() = when (byte()) {
        0 -> MotionCurve(0.0, 0.0, 1.0, 1.0)
        1 -> MotionCurve(0.25, 0.1, 0.25, 1.0)
        2 -> MotionCurve(0.42, 0.0, 1.0, 1.0)
        3 -> MotionCurve(0.0, 0.0, 0.58, 1.0)
        4 -> MotionCurve(0.42, 0.0, 0.58, 1.0)
        5 -> MotionCurve(unit().toDouble(), number().toDouble(), unit().toDouble(), number().toDouble())
        else -> error("Unknown EXKA easing")
    }

    private fun ByteBuffer.entry(exit: Boolean): MotionEntry {
        val len = short.toInt() and 65535
        check(len <= remaining())
        val bytes = slice()
        bytes.limit(len)
        val name = Charsets.UTF_8.newDecoder().decode(bytes).toString()
        position(position() + len)
        val duration = number().toDouble()
        val delay = number().toDouble()
        val count = number().toDouble()
        val direction = byte()
        val fill = byte()
        val flags = byte()
        check(duration >= 0 && count >= 0 && direction <= 3 && fill <= 3)
        check(flags and (INFINITE or PAUSED).inv() == 0 && (!exit || flags == 0))
        val iterations = if (flags and INFINITE != 0) Double.POSITIVE_INFINITY else count
        val easing = curve()
        val n = byte()
        check(n <= MAX_STOPS)
        var last = 0f
        val stops = List(n) {
            val offset = unit()
            check(offset >= last)
            last = offset
            val curve = when (byte()) {
                0 -> null
                1 -> curve()
                else -> error("Invalid EXKA stop easing")
            }
            val mask = byte()
            check(mask and (OPACITY or TRANSLATE or SCALE).inv() == 0) { "Unsupported EXKA property" }
            val alpha = if (mask and OPACITY != 0) unit() else null
            val tr = if (mask and TRANSLATE != 0) MotionTranslation(number(), number(), number(), number()) else null
            val scale = if (mask and SCALE != 0) number().also { check(it > 0) } else null
            MotionStop(offset.toDouble(), curve, alpha, tr, scale)
        }
        return MotionEntry(name, duration, delay, iterations, direction, fill, flags and PAUSED != 0, easing, stops)
    }
}
