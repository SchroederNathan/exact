package exact.android

import kotlin.math.abs
import kotlin.math.floor

// The JVM conformance test samples these clocks and per-property tracks against exact-motion.
// All distances are logical scene units. A NaN on an output means the model owns the property.
internal class MotionValues(
    var opacity: Float = Float.NaN, var scale: Float = Float.NaN,
    var x: Float = Float.NaN, var y: Float = Float.NaN,
) {
    fun clear() {
        opacity = Float.NaN
        scale = Float.NaN
        x = Float.NaN
        y = Float.NaN
    }

    fun snapshot() = MotionValues(opacity, scale, x, y)
    fun fillMissing(base: MotionValues) {
        if (opacity.isNaN()) opacity = base.opacity
        if (scale.isNaN()) scale = base.scale
        if (x.isNaN()) x = base.x
        if (y.isNaN()) y = base.y
    }

    val hasTransform get() = !x.isNaN() || !scale.isNaN()
}

private fun axis(a: Double, b: Double, t: Double): Double {
    val u = 1.0 - t
    return 3 * u * u * t * a + 3 * u * t * t * b + t * t * t
}

private fun MotionCurve.at(x: Double): Double {
    if (x <= 0.0 || x >= 1.0 || (x1 == y1 && x2 == y2)) return x
    var t = x
    for (step in 0 until 8) {
        val error = axis(x1, x2, t) - x
        if (abs(error) < 1e-7) return axis(y1, y2, t)
        val u = 1 - t
        val slope = 3 * u * u * x1 + 6 * u * t * (x2 - x1) + 3 * t * t * (1 - x2)
        if (abs(slope) < 1e-6) break
        t -= error / slope
    }
    var lo = 0.0
    var hi = 1.0
    t = x
    while (hi - lo > 1e-7) {
        if (axis(x1, x2, t) < x) lo = t else hi = t
        t = (lo + hi) * 0.5
    }
    return axis(y1, y2, t)
}

private val MotionEntry.activeDuration: Double
    get() = if (duration == 0.0 || iterations == 0.0) 0.0 else duration / 1000.0 * iterations

internal val MotionEntry.endTime: Double get() = (delay / 1000.0 + activeDuration).coerceAtLeast(0.0)

// Matching Animation::directed_progress for a resolved clock with a positive playback rate.
private fun MotionEntry.progress(elapsed: Double): Double {
    val before = elapsed < delay / 1000.0
    val after = elapsed >= endTime
    if ((before && fill and 2 == 0) || (after && fill and 1 == 0)) return Double.NaN
    val active = (elapsed - delay / 1000.0).coerceIn(0.0, activeDuration)
    val overall = when {
        duration > 0.0 -> active / (duration / 1000.0)
        before -> 0.0
        else -> iterations
    }
    var simple = if (overall.isFinite()) overall % 1.0 else 0.0
    if (simple == 0.0 && !before && active == activeDuration && iterations != 0.0) simple = 1.0
    val iteration = if (simple == 1.0) floor(overall) - 1.0 else floor(overall)
    val odd = iteration.isFinite() && iteration.toLong() and 1L != 0L
    val reverse = when (direction) {
        0 -> false
        1 -> true
        2 -> odd
        else -> !odd
    }
    return if (reverse) 1.0 - simple else simple
}

private enum class Channel { OPACITY, SCALE, TRANSLATE }

private fun MotionStop.has(channel: Channel) = when (channel) {
    Channel.OPACITY -> opacity != null
    Channel.SCALE -> scale != null
    Channel.TRANSLATE -> translate != null
}

private fun mix(a: Double, b: Double, t: Double): Float {
    val value = a + (b - a) * t
    return value.coerceIn(-Float.MAX_VALUE.toDouble(), Float.MAX_VALUE.toDouble()).toFloat()
}

private fun MotionTranslation?.xIn(width: Float, fallback: Float) =
    if (this == null) fallback.toDouble() else x + px.toDouble() * width * 0.01

private fun MotionTranslation?.yIn(height: Float, fallback: Float) =
    if (this == null) fallback.toDouble() else y + py.toDouble() * height * 0.01

private class Track(val channel: Channel, entry: MotionEntry) {
    private val stops = ArrayList<MotionStop>()
    val empty get() = stops.isEmpty()

    init {
        // Equal offsets with equal effective easing form one keyframe. Preserve distinct easings.
        for (stop in entry.stops) {
            if (!stop.has(channel)) continue
            val point = if (stop.curve == null) stop.copy(curve = entry.curve) else stop
            val i = stops.indexOfFirst { it.offset == point.offset && it.curve == point.curve }
            if (i < 0) stops.add(point) else stops[i] = point
        }
        if (!empty) {
            if (stops.first().offset > 0.0) stops.add(0, MotionStop(0.0, entry.curve, null, null, null))
            if (stops.last().offset < 1.0) stops.add(MotionStop(1.0, entry.curve, null, null, null))
        }
    }

    fun sample(
        p: Double, model: MotionValues, interrupted: MotionValues?, out: MotionValues,
        width: Float, height: Float,
    ) {
        var i = 0
        while (i + 2 < stops.size && stops[i + 1].offset <= p) i++
        val a = stops[i]
        val b = stops[i + 1]
        val t = if (b.offset == a.offset) 1.0 else a.curve!!.at((p - a.offset) / (b.offset - a.offset))
        // Only a missing start can inherit an interrupted presentation. The destination
        // continues to follow the current model, including a resized percentage basis.
        when (channel) {
            Channel.OPACITY -> {
                val from = a.opacity ?: interrupted?.opacity?.takeUnless { it.isNaN() } ?: model.opacity
                out.opacity = mix(from.toDouble(), (b.opacity ?: model.opacity).toDouble(), t).coerceIn(0f, 1f)
            }
            Channel.SCALE -> {
                val from = a.scale ?: interrupted?.scale?.takeUnless { it.isNaN() } ?: model.scale
                out.scale = mix(from.toDouble(), (b.scale ?: model.scale).toDouble(), t).coerceAtLeast(0.0001f)
            }
            Channel.TRANSLATE -> {
                val fromX = interrupted?.x?.takeUnless { it.isNaN() } ?: model.x
                val fromY = interrupted?.y?.takeUnless { it.isNaN() } ?: model.y
                out.x = mix(a.translate.xIn(width, fromX), b.translate.xIn(width, model.x), t)
                out.y = mix(a.translate.yIn(height, fromY), b.translate.yIn(height, model.y), t)
            }
        }
    }
}

private class Run(
    val entry: MotionEntry, val interrupted: MotionValues?,
    private val tracks: Array<Track> = Channel.entries.map { Track(it, entry) }.filterNot { it.empty }.toTypedArray(),
) {
    var elapsedNanos = 0L
    var previousFrame = Long.MIN_VALUE
    var settled = false

    // The retained picture owns its clock. Only immutable tracks and values are shared.
    fun copyStopped() = Run(entry, interrupted, tracks).also {
        it.elapsedNanos = elapsedNanos
        it.settled = settled
    }

    fun tick(now: Long) {
        if (!entry.paused && !settled && previousFrame != Long.MIN_VALUE) {
            elapsedNanos += (now - previousFrame).coerceAtLeast(0L)
        }
        previousFrame = maxOf(now, previousFrame)
    }

    fun sample(model: MotionValues, out: MotionValues, width: Float, height: Float): Boolean {
        if (settled && !entry.endTime.isFinite()) return false
        val elapsed = elapsedNanos / 1_000_000_000.0
        val p = entry.progress(if (settled) entry.endTime else elapsed)
        if (!p.isNaN()) for (track in tracks) track.sample(p, model, interrupted, out, width, height)
        return !settled && !entry.paused && elapsed < entry.endTime && tracks.isNotEmpty()
    }
}

internal class KeyframeTimeline {
    private var runs = emptyArray<Run>()
    val shown = MotionValues()
    var moving = false
        private set

    fun replace(entries: List<MotionEntry>) {
        // CSS matches duplicate names from the end, preserving each matched local time.
        val unmatched = runs.toMutableList()
        val next = ArrayList<Run>(entries.size)
        for (i in entries.indices.reversed()) {
            val entry = entries[i]
            val index = unmatched.indexOfLast { it.entry.name == entry.name }
            val old = if (index < 0) null else unmatched.removeAt(index)
            val run = when {
                old == null -> Run(entry, if (runs.isEmpty()) null else shown.snapshot())
                old.entry == entry -> old
                else -> Run(entry, old.interrupted).also {
                    it.elapsedNanos = old.elapsedNanos
                    it.settled = old.settled
                    if (entry.paused == old.entry.paused) it.previousFrame = old.previousFrame
                }
            }
            next.add(run)
        }
        next.reverse()
        runs = next.toTypedArray()
    }

    fun copyStopped() = KeyframeTimeline().also { copy ->
        copy.runs = Array(runs.size) { runs[it].copyStopped() }
    }

    fun stopClock() {
        for (run in runs) run.previousFrame = Long.MIN_VALUE
    }

    fun sample(model: MotionValues, width: Float, height: Float, enabled: Boolean, now: Long = Long.MIN_VALUE) {
        shown.clear()
        moving = false
        for (run in runs) {
            if (!enabled) run.settled = true
            if (now != Long.MIN_VALUE) run.tick(now)
            if (run.sample(model, shown, width, height)) moving = true
        }
    }
}
