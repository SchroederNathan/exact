@file:Suppress("UNUSED_PARAMETER", "NOTHING_TO_INLINE", "UnusedReceiverParameter")
package exact.android

import android.view.MotionEvent

internal typealias PointerTravel = Any
internal inline fun MotionEvent.pointerLocks() = 0
internal inline fun PointerTravel.track(event: MotionEvent, index: Int, density: Float) {}
internal inline fun PointerTravel.report(sample: String, cancelled: Boolean) = sample
internal inline fun MotionEvent.menuSample(sample: String, density: Float) = sample
