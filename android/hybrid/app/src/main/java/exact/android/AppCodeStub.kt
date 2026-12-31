@file:Suppress("NOTHING_TO_INLINE", "UNUSED_PARAMETER")
package exact.android

import android.content.Context

internal const val APP_CODE = false
internal const val APP_CODE_DEV = false

internal inline fun installAppCode(handle: Long, context: Context, waker: AuthFenceWaker, nowMs: Long) {}

internal inline fun wakeAppCode(handle: Long, nowMs: Long): Boolean = false

internal typealias PageSlot = Any

internal inline fun keptPage(context: Context): PageSlot? = null

internal inline fun PageSlot.read(): ByteArray? = null

internal inline fun PageSlot.write(handle: Long) {}

internal class AppCodeStreamSlot private constructor()

internal inline fun appCodeStreamPacer(
    activity: ExactActivity,
    owner: PressOwner,
    noinline sessionHandle: () -> Long,
    noinline nowMs: () -> Long,
    noinline drainOwner: () -> Unit,
): AppCodeStreamSlot? = null

internal inline fun AppCodeStreamSlot.scheduleIfPending(handle: Long) {}

internal inline fun AppCodeStreamSlot.onPause() {}

internal inline fun AppCodeStreamSlot.onResume() {}

internal inline fun AppCodeStreamSlot.onDestroy() {}
