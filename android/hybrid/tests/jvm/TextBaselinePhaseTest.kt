package exact.android

import kotlin.math.roundToInt

internal fun testTextBaselinePhase() {
    requireHybridEquals(0f, textOriginPhase(Float.NaN), "unknown origin stays on the local path")
    requireHybridEquals(0f, textOriginPhase(Float.POSITIVE_INFINITY), "non-finite origin")
    requireHybridEquals(0f, textOriginPhase(40_000_000f), "integral float")
    requireHybridEquals(-0.5f, textOriginPhase(1.5f), "half pixel rounds up")
    requireHybridEquals(-0.5f, textOriginPhase(-1.5f), "negative half pixel rounds up")
    for (i in -64..64) {
        val y = i / 64f
        val phase = textOriginPhase(y)
        requireHybridEquals(phase, textOriginPhase(y - 637f), "whole-pixel scroll")
        for (height in floatArrayOf(13f, 16.25f, 47.25f, 52.5f, 63f)) {
            for (above in floatArrayOf(9f, 10.5f, 11.75f, 12.875f)) {
                var carry = 0f
                var top = 0
                repeat(12) { line ->
                    val baseline = y.roundToInt() + top - lineAscent(above, carry, phase)
                    requireHybridEquals((y + line * height + above).roundToInt(), baseline, "line baseline")
                    val step = (height + carry).roundToInt()
                    top += step
                    carry += height - step
                    requireHybridEquals(((line + 1) * height).roundToInt(), top, "line advance")
                }
            }
        }
    }
}
