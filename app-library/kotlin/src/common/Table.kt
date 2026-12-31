// Shared tables held by Exact (LLP 1279 D4).
//
// On the Java runtime `RawBytes` is a read-only direct `java.nio.ByteBuffer` in little-endian
// order, reading Exact's memory in place. On browser WebAssembly `RawBytes` is a `ByteArray`
// filled through `exact.read` for the requested range.
package exact.app

/**
 * A raw table that Exact holds for one turn. Read it in place during that turn, or [keep] it for
 * longer. Generated `ExactAppEntry` wraps incoming [RawTable]s into typed [Table]s.
 */
class RawTable internal constructor(
    internal val runtime: Runtime,
    internal val turn: Long,
    internal val handle: Long,
    val length: Int,
    internal val raw: PlatformView,
) {
    val isEmpty: Boolean get() = length == 0

    /**
     * Reads the table's bytes. Throws [IllegalStateException] (ending the library) if the turn
     * that brought it has ended, if the library is closing, or if called off the library's turn
     * thread.
     */
    fun <T> read(block: (RawBytes) -> T): T = readRange(0, length, block)

    /**
     * Reads `[start, end)` of the table: slices in place on the Java runtime, copies only that
     * range on WebAssembly.
     */
    fun <T> readRange(start: Int, end: Int, block: (RawBytes) -> T): T {
        validateTurn()
        checkRange(start, end, length)
        return raw.readRange(handle, start, end, block)
    }

    /**
     * Asks Exact in this turn to keep the table for longer. The answer arrives in a later turn.
     * Throws immediately if the turn that brought the table has already ended.
     */
    suspend fun keep(): Kept {
        validateTurn()
        val ctx = currentCallContext()
        if (ctx.runtime !== runtime) {
            throw IllegalStateException("this table belongs to another library")
        }
        return runtime.keep(ctx.callId, handle, length, raw)
    }

    internal fun validateTurn() {
        if (!runtime.shared.isOnTurnThread() || runtime.currentTurn != turn) {
            throw IllegalStateException("this table was good for an earlier turn; keep it")
        }
    }
}

/**
 * A kept table that any thread can read until [close] is called.
 *
 * Kotlin has no deterministic destructor, so callers close each [Kept] handle explicitly (usually
 * with [use]). When the last holder for a handle closes, Exact receives one `EXACT_RELEASE`.
 */
class Kept internal constructor(
    private val shared: SharedState,
    internal val handle: Long,
    val length: Int,
    private val raw: PlatformView,
) : AutoCloseable {
    private val lock = PlatformLock()
    private var closed = false
    private var activeReaders = 0
    private var pendingRelease = false

    val isEmpty: Boolean get() = length == 0

    /** Creates an additional holder for the same kept table. Each holder must call [close]. */
    fun retain(): Kept {
        lock.withLock {
            if (closed) {
                throw IllegalStateException("this kept table was already closed")
            }
            shared.addHolds(handle, 1)
        }
        return Kept(shared, handle, length, raw)
    }

    fun <T> read(block: (RawBytes) -> T): T = readRange(0, length, block)

    fun <T> readRange(start: Int, end: Int, block: (RawBytes) -> T): T {
        checkRange(start, end, length)
        lock.withLock {
            if (closed) {
                throw IllegalStateException("this kept table was already closed")
            }
            activeReaders++
        }
        try {
            return raw.readRange(handle, start, end, block)
        } finally {
            val releaseNow = lock.withLock {
                activeReaders--
                if (activeReaders == 0 && pendingRelease) {
                    pendingRelease = false
                    true
                } else {
                    false
                }
            }
            if (releaseNow) {
                shared.releaseHold(handle)
            }
        }
    }

    override fun close() {
        val releaseNow = lock.withLock {
            if (closed) return
            closed = true
            if (activeReaders == 0) {
                true
            } else {
                pendingRelease = true
                false
            }
        }
        if (releaseNow) {
            shared.releaseHold(handle)
        }
    }
}

private fun checkRange(start: Int, end: Int, length: Int) {
    if (start < 0 || end < start || end > length) {
        throw IndexOutOfBoundsException("range $start..$end is outside table of $length bytes")
    }
}
