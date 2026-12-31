// Optional `kotlinx.coroutines` integration for `app.kt` on Android and JVM (LLP 1279 D6).
//
// Compiled into `exact-coroutines.jar` and staged only when the app uses `kotlinx.coroutines`,
// keeping apps that do not use it at zero extra bytes (P9).
package exact.app

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Job
import kotlinx.coroutines.Runnable
import kotlin.coroutines.ContinuationInterceptor
import kotlin.coroutines.CoroutineContext
import kotlin.coroutines.coroutineContext

/**
 * `kotlinx.coroutines.CoroutineDispatcher` backed by Exact's per-library turn queue.
 *
 * Every `suspend` source runs on this dispatcher. Switching to `Dispatchers.IO` or
 * `Dispatchers.Default` via `withContext(...)` executes off-thread and resumes back onto Exact's
 * turn thread when the block finishes.
 */
class ExactDispatcher internal constructor(
    private val enqueue: (() -> Unit) -> Unit,
    private val isOnTurnThread: () -> Boolean,
) : CoroutineDispatcher() {
    override fun isDispatchNeeded(context: CoroutineContext): Boolean = true

    override fun dispatch(context: CoroutineContext, block: Runnable) {
        enqueue { block.run() }
    }

    /** True when currently running on Exact's turn thread inside a turn. */
    fun isOnExactTurnThread(): Boolean = isOnTurnThread()
}

/** Returns the active [ExactDispatcher] for the current Exact source call. */
suspend fun exactDispatcher(): ExactDispatcher =
    coroutineContext[ContinuationInterceptor] as? ExactDispatcher
        ?: throw ExactError.code("E_CONTEXT", "not inside an Exact coroutine")

/** Instantiated reflectively per `Runtime` when `exact-coroutines.jar` is present (P9, P12). */
class ExactCoroutinesBridge : CoroutinesBridge {
    override fun createCallContext(
        enqueue: (() -> Unit) -> Unit,
        isOnTurnThread: () -> Boolean,
        registerCancel: (() -> Unit) -> Unit,
    ): CoroutineContext {
        val job = Job()
        registerCancel { job.cancel() }
        return ExactDispatcher(enqueue, isOnTurnThread) + job
    }
}
