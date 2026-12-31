// Public API for Kotlin app libraries (LLP 1279.000 D2, D3, D5).
// Shared unchanged between the Java runtime (JVM/Android) and browser WebAssembly.
package exact.app

import kotlin.coroutines.coroutineContext

/**
 * An app's sources. The build generates `call` from the app's Contract.
 *
 * Every call runs serially on Exact's turn thread, so instances can hold ordinary mutable fields
 * without locks. Override [close] to signal any background work before Exact waits for threads
 * and kept tables during shutdown.
 */
interface App {
    suspend fun call(source: String, args: List<Value>, tables: List<RawTable>): Value
    fun close() {}
}

/** Optional interface for typed `app.kt` classes that want a cleanup hook when the opening closes. */
interface ClosableApp {
    fun close()
}

/**
 * Why a source has no value. Any other [Throwable] escaping [App.call] ends the turn with a
 * failure and closes the library.
 */
class ExactError(val code: String, override val message: String) : Exception(message) {
    companion object {
        fun code(code: String, message: String): ExactError = ExactError(code, message)
    }
}

/** HTTP requests executed by Exact on behalf of the active call or session. */
object Http {
    data class Header(val name: String, val value: String)

    sealed class Timeout {
        /** Ends only silence, not a long transfer. */
        data object Idle : Timeout()
        /** No time limit. */
        data object None : Timeout()
        /** Ends the request after this many milliseconds in all. */
        data class Milliseconds(val ms: Long) : Timeout()
    }

    class Request(
        val method: String,
        val url: String,
        val headers: List<Header> = emptyList(),
        val body: ByteArray? = null,
        val timeout: Timeout = Timeout.Idle,
    ) {
        fun header(name: String, value: String): Request =
            Request(method, url, headers + Header(name, value), body, timeout)

        fun bearer(token: String): Request = header("Authorization", "Bearer $token")

        fun body(body: ByteArray): Request = Request(method, url, headers, body, timeout)

        fun body(body: String): Request = Request(method, url, headers, body.encodeToByteArray(), timeout)

        fun <T> json(encoder: ExactJsonEncoder<T>, value: T): Request =
            header("Content-Type", "application/json").body(encodeJsonBytes(encoder, value))

        fun json(value: String): Request = json(JsonCodecs.string, value)

        fun json(value: Double): Request = json(JsonCodecs.number, value)

        fun json(value: Boolean): Request = json(JsonCodecs.bool, value)

        fun timeout(milliseconds: Long): Request =
            Request(method, url, headers, body, Timeout.Milliseconds(maxOf(1L, milliseconds)))

        fun noTimeout(): Request = Request(method, url, headers, body, Timeout.None)

        suspend fun send(): Reply = Http.send(method, url, headers, body, timeout)
    }

    class Reply(
        val status: Int,
        val headers: List<Header> = emptyList(),
        val body: ByteArray,
    ) {
        /** Finds the first header whose name matches without regard to ASCII case. */
        fun header(name: String): String? {
            for (header in headers) {
                if (asciiEqualsIgnoreCase(header.name, name)) return header.value
            }
            return null
        }

        /** Decodes the reply body as strict UTF-8 text. */
        fun text(): String = try {
            body.decodeToString(throwOnInvalidSequence = true)
        } catch (_: Exception) {
            throw ExactError.code("E_TEXT", "reply body is not valid UTF-8")
        }

        /** Decodes the reply body as strict RFC 8259 JSON using [decoder]. */
        fun <T> json(decoder: ExactJsonDecoder<T>): T = decodeJson(decoder, body)

        override fun equals(other: Any?): Boolean =
            other is Reply && status == other.status && headers == other.headers && body.contentEquals(other.body)

        override fun hashCode(): Int = (31 * status + headers.hashCode()) * 31 + body.contentHashCode()
    }

    fun request(method: String, url: String): Request = Request(method, url)

    fun get(url: String): Request = Request("GET", url)

    fun post(url: String): Request = Request("POST", url)

    fun post(url: String, body: ByteArray): Request = Request("POST", url, emptyList(), body)

    fun post(url: String, body: String): Request = Request("POST", url, emptyList(), body.encodeToByteArray())

    fun put(url: String): Request = Request("PUT", url)

    fun patch(url: String): Request = Request("PATCH", url)

    fun delete(url: String): Request = Request("DELETE", url)

    suspend fun send(
        method: String,
        url: String,
        headers: List<Header> = emptyList(),
        body: ByteArray? = null,
        timeout: Timeout = Timeout.Idle,
    ): Reply {
        val ctx = currentCallContextAnyThread()
        return ctx.runtime.send(ctx.callId, method, url, headers, body, timeout)
    }
}

private fun asciiEqualsIgnoreCase(a: String, b: String): Boolean {
    if (a.length != b.length) return false
    for (i in 0 until a.length) {
        var ca = a[i].code
        var cb = b[i].code
        if (ca in 65..90) ca += 32
        if (cb in 65..90) cb += 32
        if (ca != cb) return false
    }
    return true
}

/** Whether an earlier library of this session failed, so its state is gone. */
fun afterFailure(): Boolean = currentAfterFailureFlag()

/** Closes this library after the current turn. The next call opens a new one. */
suspend fun reopen() {
    currentCallContext().runtime.requestReopen()
}

/** Yields the current coroutine to a later wave or turn so other calls are never starved. */
suspend fun yieldTurn() {
    val ctx = currentCallContext()
    ctx.runtime.yieldCall(ctx.callId)
}

/** A child coroutine running on the library's turn thread under the active call. */
class Task<T> internal constructor(
    private val runtime: Runtime,
    internal val childState: CallState,
    private val parentState: CallState,
) {
    private var completed = false
    internal var awaited = false
        private set
    private var result: Result<T>? = null
    private var waiters: MutableList<Waiter<T>>? = null

    internal fun complete(value: Result<T>) {
        if (completed) return
        completed = true
        result = value
        val pending = waiters ?: return
        waiters = null
        var delivered = false
        for (w in pending) {
            if (w.resolve(value)) delivered = true
        }
        if (delivered) {
            awaited = true
            parentState.children.remove(this)
        }
    }

    internal fun completeCancelled() {
        if (!completed) {
            complete(Result.failure(CallCancelledException()))
        } else if (!awaited) {
            val unawaited = result?.getOrNull()
            if (unawaited is Kept) {
                awaited = true
                result = Result.failure(CallCancelledException())
                unawaited.close()
            }
        }
    }

    fun cancel() {
        childState.cancel()
        completeCancelled()
    }

    suspend fun await(): T {
        val ctx = currentCallContext()
        if (ctx.runtime !== runtime) {
            throw ExactError("E_CONTEXT", "cannot await a task from another library")
        }
        ctx.runtime.checkNotCancelled(ctx.callId)
        if (completed) {
            awaited = true
            parentState.children.remove(this)
            return result!!.getOrThrow()
        }
        val w = Waiter<T>()
        val list = waiters ?: ArrayList<Waiter<T>>(1).also { waiters = it }
        list.add(w)
        try {
            return runtime.awaitWaiter(ctx.callId, w)
        } finally {
            waiters?.remove(w)
        }
    }
}

/** Starts a child task on the library's turn thread scoped to the active call. */
suspend fun <T> fork(block: suspend () -> T): Task<T> {
    val ctx = currentCallContext()
    return ctx.runtime.startChild(ctx.callId, block)
}

/** Structured concurrency scope that cancels its unfinished tasks on failure or exit. */
class TaskScope internal constructor(private val runtime: Runtime, private val callId: Long) {
    private val launched = ArrayList<Task<*>>()

    fun <T> async(block: suspend () -> T): Task<T> {
        val child = runtime.startChild(callId, block)
        launched.add(child)
        return child
    }

    internal fun cancelAll() {
        for (child in launched) child.cancel()
        launched.clear()
    }
}

/** Awaits every task in the collection in order, returning their values. */
suspend fun <T> Collection<Task<T>>.awaitAll(): List<T> {
    val out = ArrayList<T>(size)
    for (item in this) out.add(item.await())
    return out
}

/** Runs [block] in a structured [TaskScope]; cancels remaining tasks if [block] throws. */
suspend fun <T> taskScope(block: suspend TaskScope.() -> T): T {
    val ctx = currentCallContext()
    val scope = TaskScope(ctx.runtime, ctx.callId)
    return try {
        scope.block()
    } catch (t: Throwable) {
        scope.cancelAll()
        throw t
    }
}

/**
 * Starts work owned by the open library rather than by the active call (LLP 1279.000 D3).
 * Requests started inside [block] name the session as their cause, outlive the call that spawned
 * them, and are cancelled when the library closes.
 */
suspend fun spawn(block: suspend () -> Unit) {
    val ctx = currentCallContext()
    ctx.runtime.startSpawned(block)
}

/** Opt-in marker for read-only test hooks in `exact.app`. */
@RequiresOptIn(level = RequiresOptIn.Level.ERROR)
@Retention(AnnotationRetention.BINARY)
annotation class ExactTestingApi

/** Number of dispatcher tasks run during the previous turn of this opening (tests only). */
@ExactTestingApi
suspend fun lastTurnJobCount(): Int = currentCallContext().runtime.lastTurnJobCount

/** One entry in a library's `exports` list. */
data class Export(val isFunction: Boolean, val name: String, val digest: String) {
    companion object {
        fun source(name: String, digest: String): Export = Export(false, name, digest)
        fun function(name: String, digest: String): Export = Export(true, name, digest)

        fun encode(exports: List<Export>): ByteArray {
            val list = exports.map { export ->
                Value.List(
                    listOf(
                        Value.Number(
                            (if (export.isFunction) Abi.EXPORT_FUNCTION else Abi.EXPORT_SOURCE).toDouble()
                        ),
                        Value.Text(export.name),
                        Value.Text(export.digest),
                    )
                )
            }
            return Value.List(list).encoded()
        }
    }
}

/** Marker returned by [exactExport] in `app.kt`. The build generates typed dispatch in `ExactEntry.kt`. */
object ExactExportMarker

/** Names the app class and its exported Contract sources (and optional direct functions) once in `app.kt`. */
fun <A : Any> exactExport(
    makeApp: () -> A,
    vararg sources: String,
    direct: List<String> = emptyList(),
): ExactExportMarker = ExactExportMarker

/** Names exported synchronous direct functions in a direct-only `app.kt`. */
fun exactExport(direct: List<String>): ExactExportMarker = ExactExportMarker

internal suspend fun currentCallContextAnyThread(): CallContext =
    coroutineContext[CallContext]
        ?: throw ExactError("E_CONTEXT", "only the code of a source can do this, on the library's thread")

internal suspend fun currentCallContext(): CallContext {
    val ctx = currentCallContextAnyThread()
    if (!ctx.runtime.shared.isOnTurnThread()) {
        throw ExactError("E_CONTEXT", "only the code of a source can do this, on the library's thread")
    }
    return ctx
}
