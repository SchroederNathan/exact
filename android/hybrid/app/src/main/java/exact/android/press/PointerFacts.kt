package exact.android

import android.view.KeyEvent
import android.view.MotionEvent

internal fun MotionEvent.pointerLocks(): Int {
    var flags = 0
    if (metaState and KeyEvent.META_CAPS_LOCK_ON != 0) flags = flags or 64
    if (metaState and KeyEvent.META_NUM_LOCK_ON != 0) flags = flags or 128
    if (metaState and KeyEvent.META_SCROLL_LOCK_ON != 0) flags = flags or 256
    return flags
}

/** Only the contact that Android's canvas holds has a previous point. */
internal open class PointerTravel {
    private var originX = 0f
    private var originY = 0f
    private var crossed = false
    private var beyond = false
    private var finger = false
    private var pressPoint: String? = null
    private var x = Float.NaN
    private var y = Float.NaN
    private var width = 1f
    private var height = 1f
    private var dx = 0f
    private var dy = 0f

    fun track(event: MotionEvent, index: Int, density: Float) {
        val nextX = event.getX(index)
        val nextY = event.getY(index)
        if (!x.isFinite()) {
            originX = nextX
            originY = nextY
            finger = event.pointerType(index) == 16
        } else {
            dx = (nextX - x) / density
            dy = (nextY - y) / density
        }
        beyond = kotlin.math.hypot(nextX - originX, nextY - originY) > 4f * density
        x = nextX
        y = nextY
        if (finger) {
            fun length(px: Float) = (px / density).takeIf { it.isFinite() && it > 0 } ?: 1f
            width = length(event.getTouchMinor(index))
            height = length(event.getTouchMajor(index))
        }
    }

    fun report(sample: String, cancelled: Boolean): String {
        val mx = if (cancelled) 0f else dx
        val my = if (cancelled) 0f else dy
        var value = sample
        if (width != 1f || height != 1f || mx != 0f || my != 0f) value += "|$width,$height,$mx,$my"
        // Capture takes effect on the event after a move exceeds four dp.
        if (crossed) value += "!"
        if (beyond) crossed = true
        if (finger) {
            val first = pressPoint
            if (first == null) {
                pressPoint = sample.substring(0, sample.indexOf(',', sample.indexOf(',') + 1))
            } else if (!sample.startsWith("$first,")) {
                value += "@$first"
            }
        }
        return value
    }
}

internal fun MotionEvent.menuSample(sample: String, density: Float) =
    PointerTravel().apply { track(this@menuSample, 0, density) }.report(sample, false)
