package exact.android

import android.os.SystemClock

internal const val ANIMATION_START = true

/** EXKA is base64. A leading @ carries the start on elapsedRealtime, outside the animation list.
 * Signed subtraction recovers the distance even across a wrap of the scene clock. */
internal fun timedKeyframes(wire: String): String {
    val end = wire.indexOf(':')
    val start = wire.substring(1, end).toInt()
    val age = SystemClock.elapsedRealtime().toInt() - start
    return wire.substring(0, end) + ":" + age + wire.substring(end)
}

internal fun GestureController.rejoinSession() {
    for (slot in styles.values) {
        if (slot.style.keyframes?.startsWith('@') == true) slot.pending = true
    }
}
