package exact.android

import android.graphics.Path
import java.nio.ByteBuffer

// The Kotlin compiler folds every call away. Fixed drawings and colour overrides
// keep no storage for live paths.
internal const val BOUND_PATHS = false
internal typealias PathTarget = Any
internal typealias PathBindings = Any
internal typealias PathPart = Any

internal var PathTarget.pathSite: Int
    get() = -1
    set(_) = error("Unselected path target")
internal var PathBindings.pathRules: Map<Int, Path.FillType>?
    get() = null
    set(_) = error("Unselected path rules")
internal var PathPart.outline: Path?
    get() = null
    set(_) = error("Unselected path outline")

internal fun ByteBuffer.readBoundPath(): ByteBuffer = error("Unselected path reader")
internal fun ByteBuffer.boundVerbCount(): Int = error("Unselected path reader")
