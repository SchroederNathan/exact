package exact.android

import android.graphics.Paint
import android.graphics.Path
import java.nio.ByteBuffer

internal const val BOUND_DASHES = false
internal typealias BoundDashes = Any
internal typealias LiveDashes = Any
internal typealias DashCuts = Any

internal fun readBoundDashes(@Suppress("UNUSED_PARAMETER") buf: ByteBuffer): BoundDashes? = null
internal fun dashCuts(): DashCuts? = null
internal fun liveDashes(
    @Suppress("UNUSED_PARAMETER") lengths: FloatArray,
    @Suppress("UNUSED_PARAMETER") offset: Float,
): LiveDashes? = null
internal fun LiveDashes.bind(@Suppress("UNUSED_PARAMETER") offset: Boolean) = Unit
internal fun readPathLengths(
    @Suppress("UNUSED_PARAMETER") record: ByteBuffer,
    @Suppress("UNUSED_PARAMETER") dashes: (Int) -> LiveDashes?,
) = Unit
internal fun DashCuts.dash(
    @Suppress("UNUSED_PARAMETER") paint: Paint,
    @Suppress("UNUSED_PARAMETER") dashes: LiveDashes,
    @Suppress("UNUSED_PARAMETER") outline: Path,
    @Suppress("UNUSED_PARAMETER") now: BoundDashes?,
): Boolean = true
