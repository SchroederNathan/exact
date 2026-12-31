// Per-library ContinuationInterceptor, turn loop, batching with EXACT_AGAIN, and close
// (LLP 1279 D1, LLP 1279.000 D3, D5).
package exact.app

import kotlin.coroutines.AbstractCoroutineContextElement
import kotlin.coroutines.Continuation
import kotlin.coroutines.ContinuationInterceptor
import kotlin.coroutines.CoroutineContext
import kotlin.coroutines.createCoroutine
import kotlin.coroutines.intrinsics.COROUTINE_SUSPENDED
import kotlin.coroutines.intrinsics.suspendCoroutineUninterceptedOrReturn
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/** Maximum job waves per turn so a coroutine that always yields never prevents the turn ending. */
private const val MAX_WAVES_PER_TURN = 16

/** Maximum drain turns in `close` for coroutines that ignore cancellation. */
private const val MAX_CLOSE_TURNS = 64

internal class CallCancelledException : Exception("the call was cancelled")

internal class CallContext(
    val runtime: Runtime,
    val callId: Long,
) : AbstractCoroutineContextElement(Key) {
    companion object Key : CoroutineContext.Key<CallContext>
}

/**
 * Dispatcher owned by one open library. Every continuation resumed through this interceptor runs
 * on Exact's turn thread; a resume from another thread wakes Exact and runs in the next turn.
 */
internal class LibraryDispatcher(private val shared: SharedState) :
    AbstractCoroutineContextElement(ContinuationInterceptor),
    ContinuationInterceptor {

    override fun <T> interceptContinuation(continuation: Continuation<T>): Continuation<T> =
        DispatchedContinuation(this, continuation)

    internal fun enqueue(task: () -> Unit) {
        shared.enqueue(task)
    }

    internal fun drain(maxWaves: Int, shouldStop: () -> Boolean): Int {
        var ran = 0
        for (wave in 0 until maxWaves) {
            if (shouldStop()) return ran
            val batch = shared.takeQueued()
            if (batch.isEmpty()) return ran
            for (i in batch.indices) {
                if (shouldStop()) {
                    shared.prependQueued(batch.subList(i, batch.size))
                    return ran
                }
                ran++
                batch[i]()
            }
        }
        return ran
    }
}

private class DispatchedContinuation<T>(
    private val dispatcher: LibraryDispatcher,
    private val delegate: Continuation<T>,
) : Continuation<T> {
    override val context: CoroutineContext get() = delegate.context

    override fun resumeWith(result: Result<T>) {
        dispatcher.enqueue { delegate.resumeWith(result) }
    }
}

/**
 * Single-shot continuation bridge safe against completion racing with cancellation across threads.
 */
internal class Waiter<T> {
    private val lock = PlatformLock()
    private var continuation: Continuation<T>? = null
    private var resolved: Result<T>? = null

    fun resolve(result: Result<T>): Boolean {
        var cont: Continuation<T>? = null
        val won = lock.withLock {
            if (resolved != null) {
                false
            } else {
                resolved = result
                cont = continuation
                continuation = null
                true
            }
        }
        if (!won) return false
        cont?.resumeWith(result)
        return true
    }

    suspend fun await(): T = kotlin.coroutines.suspendCoroutine { cont ->
        val immediate = lock.withLock {
            val r = resolved
            if (r != null) {
                r
            } else {
                continuation = cont
                null
            }
        }
        if (immediate != null) {
            cont.resumeWith(immediate)
        }
    }
}

/**
 * Optional bridge supplied by `exact-coroutines.jar` when an app uses `kotlinx.coroutines`.
 * Keeps apps without `kotlinx.coroutines` free of any coroutines dependency (P9).
 */
interface CoroutinesBridge {
    fun createCallContext(
        enqueue: (() -> Unit) -> Unit,
        isOnTurnThread: () -> Boolean,
        registerCancel: (() -> Unit) -> Unit,
    ): CoroutineContext
}

internal class CallState(val id: Long) {
    var cancelled: Boolean = false
    val waiters = LinkedHashSet<Waiter<*>>()
    val children = ArrayList<Task<*>>()
    val onCancelHooks = ArrayList<() -> Unit>()

    fun cancel() {
        if (cancelled) return
        val stack = ArrayDeque<CallState>()
        stack.addLast(this)
        val err = Result.failure<Nothing>(CallCancelledException())
        while (stack.isNotEmpty()) {
            val current = stack.removeLast()
            if (current.cancelled) continue
            current.cancelled = true
            val hookSnapshot = current.onCancelHooks.toList()
            current.onCancelHooks.clear()
            for (hook in hookSnapshot) {
                try {
                    hook()
                } catch (_: Throwable) {
                }
            }
            val childSnapshot = current.children.toList()
            current.children.clear()
            for (child in childSnapshot) {
                stack.addLast(child.childState)
                child.completeCancelled()
            }
            val waiterSnapshot = current.waiters.toList()
            current.waiters.clear()
            for (waiter in waiterSnapshot) {
                @Suppress("UNCHECKED_CAST")
                (waiter as Waiter<Any?>).resolve(err)
            }
        }
    }
}

internal class OutView(
    val bytes: ByteArray,
    val ownedTable: Boolean,
    val mainClosure: Boolean = false,
)

private class WorkItem(
    val call: Long,
    val request: Long?,
    val fields: MutableList<Value>,
    val body: ByteArray? = null,
    val timeout: Http.Timeout? = null,
    val viewIndex: Int? = null,
    val tableBytes: ByteArray? = null,
    val answerHandle: Long? = null,
    val keptTable: Kept? = null,
    val mainClosureId: Long? = null,
    val autoHold: PlatformAutoHold? = null,
)

private class ReplyEntry(val call: Long, val waiter: Waiter<Http.Reply>)

private class KeepEntry(
    val length: Int,
    val raw: PlatformView,
    val waiters: MutableList<Waiter<Kept>>,
)

/** Per-opening runtime state. Nothing is shared across openings (P12). */
internal class Runtime(val shared: SharedState) {
    val dispatcher = LibraryDispatcher(shared)
    private val coroutinesBridge: CoroutinesBridge? = discoverCoroutinesBridge()

    private fun callContextFor(callId: Long, state: CallState): CoroutineContext {
        val callCtx = CallContext(this, callId)
        val bridge = coroutinesBridge
        if (bridge != null) {
            return bridge.createCallContext(
                enqueue = { task -> shared.enqueue(task) },
                isOnTurnThread = { shared.isOnTurnThread() },
                registerCancel = { hook -> state.onCancelHooks.add(hook) },
            ) + callCtx
        }
        return dispatcher + callCtx
    }

    private suspend fun ensureTurnThread() {
        if (!shared.isOnTurnThread()) {
            suspendCoroutineUninterceptedOrReturn<Unit> { cont ->
                shared.enqueue { cont.resume(Unit) }
                COROUTINE_SUSPENDED
            }
        }
    }

    var currentTurn: Long = 0L
    var afterFailure: Boolean = false
    var lastTurnJobCount: Int = 0
    var reopenRequested: Boolean = false
    var turnFailed: Boolean = false

    internal val calls = LinkedHashMap<Long, CallState>()
    internal val childCalls = LinkedHashMap<Long, CallState>()
    private var nextChildId: Long = -1L

    private val work = ArrayDeque<WorkItem>()
    internal val keeps = ArrayList<Long>()
    private var nextRequest: Long = 0L
    private val replies = LinkedHashMap<Long, ReplyEntry>()
    private val keeping = LinkedHashMap<Long, KeepEntry>()

    internal var wallSecs: Long = 0L
    internal var wallNanos: Long = 0L
    internal var monoSecs: Long = 0L
    internal var monoNanos: Long = 0L
    internal val random = ChaChaRandom()
    private var nextTimer: Long = 0L
    private val timers = LinkedHashMap<Long, Pair<Long, Waiter<Unit>>>()
    internal var lifeState: LifeState = LifeState.FOREGROUND
    private val lifeQueue = ArrayDeque<LifeEvent>()
    private val lifeWaiters = ArrayDeque<Waiter<LifeEvent>>()
    private val secretWaiters = LinkedHashMap<Long, Pair<Long, Waiter<ServiceDataReply>>>()
    private val fileWaiters = LinkedHashMap<Long, Pair<Long, Waiter<ServiceDataReply>>>()
    private val bgWaiters = LinkedHashMap<Long, Pair<Long, Waiter<Value>>>()
    private val platformMainWaiters = LinkedHashMap<Long, Pair<Long, Waiter<Unit>>>()
    private val mainClosuresLock = PlatformLock()
    private var nextMainClosure: Long = 0L
    private val mainClosures = LinkedHashMap<Long, (Int, Any?, Any?, Any?) -> Unit>()

    fun requestReopen() {
        reopenRequested = true
    }

    fun callState(callId: Long): CallState? =
        if (callId >= 0) calls[callId] else childCalls[callId]

    fun isCancelled(callId: Long): Boolean {
        val state = callState(callId) ?: return true
        return state.cancelled
    }

    fun checkNotCancelled(callId: Long) {
        if (isCancelled(callId)) throw CallCancelledException()
    }

    internal suspend fun <T> awaitWaiter(callId: Long, waiter: Waiter<T>): T {
        val state = callState(callId) ?: throw CallCancelledException()
        if (state.cancelled) throw CallCancelledException()
        state.waiters.add(waiter)
        try {
            return waiter.await()
        } finally {
            state.waiters.remove(waiter)
        }
    }

    internal suspend fun yieldCall(callId: Long) {
        // Always suspend before checking cancellation so an uncooperative coroutine that catches
        // cancellation around `yield()` still yields the turn and respects `MAX_CLOSE_TURNS`.
        suspendCoroutineUninterceptedOrReturn<Unit> { cont ->
            shared.enqueue {
                if (isCancelled(callId)) {
                    cont.resumeWithException(CallCancelledException())
                } else {
                    cont.resume(Unit)
                }
            }
            COROUTINE_SUSPENDED
        }
    }

    internal fun <T> startChild(parentCallId: Long, block: suspend () -> T): Task<T> {
        val parentState = callState(parentCallId) ?: throw CallCancelledException()
        if (parentState.cancelled) throw CallCancelledException()
        val rootCallId = rootCallIdOf(parentCallId)
        val childId = nextChildId--
        val childState = CallState(rootCallId)
        childCalls[childId] = childState
        val deferred = Task<T>(this, childState, parentState)
        parentState.children.add(deferred)
        val completion = object : Continuation<T> {
            override val context: CoroutineContext = callContextFor(childId, childState)
            override fun resumeWith(result: Result<T>) {
                childCalls.remove(childId)
                childState.cancel()
                deferred.complete(result)
                // Keep an unawaited Kept child attached until awaited or cancelled so a failing
                // parent closes it instead of leaking the hold.
                if (deferred.awaited || result.getOrNull() !is Kept) {
                    parentState.children.remove(deferred)
                }
            }
        }
        // `createCoroutine` intercepts the initial continuation through `LibraryDispatcher`.
        val wrapped: suspend () -> T = {
            if (childState.cancelled) throw CallCancelledException()
            block()
        }
        wrapped.createCoroutine(completion).resume(Unit)
        return deferred
    }

    internal fun startSpawned(block: suspend () -> Unit) {
        val spawnedId = nextChildId--
        val state = CallState(Abi.SESSION)
        childCalls[spawnedId] = state
        val completion = object : Continuation<Unit> {
            override val context: CoroutineContext = callContextFor(spawnedId, state)
            override fun resumeWith(result: Result<Unit>) {
                val wasCancelled = state.cancelled
                childCalls.remove(spawnedId)
                state.cancel()
                result.onFailure { error ->
                    if (!wasCancelled && error !is CallCancelledException) {
                        turnFailed = true
                    }
                }
            }
        }
        val wrapped: suspend () -> Unit = {
            if (state.cancelled) throw CallCancelledException()
            block()
        }
        wrapped.createCoroutine(completion).resume(Unit)
    }

    private fun rootCallIdOf(callId: Long): Long =
        if (callId >= 0) callId else (childCalls[callId]?.id ?: callId)

    internal suspend fun send(
        callId: Long,
        method: String,
        url: String,
        headers: List<Http.Header>,
        body: ByteArray?,
        timeout: Http.Timeout = Http.Timeout.Idle,
    ): Http.Reply {
        ensureTurnThread()
        val rootId = rootCallIdOf(callId)
        val state = callState(callId)
        if (state == null || state.cancelled || (rootId != Abi.SESSION && !calls.containsKey(rootId))) {
            throw ExactError("E_NETWORK", "the call that sent it was dropped")
        }
        val number = ++nextRequest
        val waiter = Waiter<Http.Reply>()
        replies[number] = ReplyEntry(rootId, waiter)
        val encodedHeaders = Value.List(
            headers.map { Value.List(listOf(Value.Text(it.name), Value.Text(it.value))) }
        )
        work.addLast(
            WorkItem(
                call = rootId,
                request = number,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_SEND.toDouble()),
                    Value.Number(rootId.toDouble()),
                    Value.Number(number.toDouble()),
                    Value.Text(method),
                    Value.Text(url),
                    encodedHeaders,
                ),
                body = body,
                timeout = timeout,
            )
        )
        return awaitWaiter(callId, waiter)
    }

    internal fun updateClock(ws: Long, wn: Long, ms: Long, mn: Long, entropy: LongArray) {
        wallSecs = ws
        wallNanos = wn
        monoSecs = ms
        monoNanos = mn
        random.reseed(entropy)
    }

    internal suspend fun sleep(callId: Long, seconds: Long, nanos: Long) {
        val rootId = rootCallIdOf(callId)
        checkNotCancelled(callId)
        val tid = ++nextTimer
        val waiter = Waiter<Unit>()
        timers[tid] = Pair(rootId, waiter)
        work.addLast(
            WorkItem(
                call = rootId,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_TIMER_SET.toDouble()),
                    Value.Number(rootId.toDouble()),
                    Value.Number(tid.toDouble()),
                    Value.Number(seconds.toDouble()),
                    Value.Number(nanos.toDouble()),
                ),
                body = null,
            )
        )
        awaitWaiter(callId, waiter)
    }

    internal suspend fun nextLifeEvent(callId: Long): LifeEvent {
        checkNotCancelled(callId)
        if (lifeQueue.isNotEmpty()) return lifeQueue.removeFirst()
        val waiter = Waiter<LifeEvent>()
        lifeWaiters.addLast(waiter)
        return awaitWaiter(callId, waiter)
    }

    internal suspend fun secretOp(
        callId: Long,
        action: Int,
        key: String,
        data: ByteArray?,
        options: Value,
    ): ServiceDataReply {
        val rootId = rootCallIdOf(callId)
        checkNotCancelled(callId)
        val number = ++nextRequest
        val waiter = Waiter<ServiceDataReply>()
        secretWaiters[number] = Pair(rootId, waiter)
        work.addLast(
            WorkItem(
                call = rootId,
                request = number,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_SECRET.toDouble()),
                    Value.Number(rootId.toDouble()),
                    Value.Number(number.toDouble()),
                    Value.Number(action.toDouble()),
                    Value.Text(key),
                    Value.none,
                    options,
                ),
                body = data,
                viewIndex = 5,
            )
        )
        return awaitWaiter(callId, waiter)
    }

    internal suspend fun fileOp(
        callId: Long,
        action: Int,
        arg: String,
        data: ByteArray?,
        extra: Value,
    ): ServiceDataReply {
        val rootId = rootCallIdOf(callId)
        checkNotCancelled(callId)
        val number = ++nextRequest
        val waiter = Waiter<ServiceDataReply>()
        fileWaiters[number] = Pair(rootId, waiter)
        work.addLast(
            WorkItem(
                call = rootId,
                request = number,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_FILE.toDouble()),
                    Value.Number(rootId.toDouble()),
                    Value.Number(number.toDouble()),
                    Value.Number(action.toDouble()),
                    Value.Text(arg),
                    Value.none,
                    extra,
                ),
                body = data,
                viewIndex = 5,
            )
        )
        return awaitWaiter(callId, waiter)
    }

    internal suspend fun bgOp(callId: Long, action: Int, taskId: String, extra: Value): Value {
        val rootId = rootCallIdOf(callId)
        checkNotCancelled(callId)
        val number = ++nextRequest
        val waiter = Waiter<Value>()
        bgWaiters[number] = Pair(rootId, waiter)
        work.addLast(
            WorkItem(
                call = rootId,
                request = number,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_BG.toDouble()),
                    Value.Number(rootId.toDouble()),
                    Value.Number(number.toDouble()),
                    Value.Number(action.toDouble()),
                    Value.Text(taskId),
                    extra,
                ),
                body = null,
            )
        )
        return awaitWaiter(callId, waiter)
    }

    internal fun deliverTimerFired(timerId: Long) {
        timers.remove(timerId)?.second?.resolve(Result.success(Unit))
    }

    internal fun deliverLife(kind: Int, taskId: Long) {
        if (kind == Abi.LIFE_FOREGROUND) lifeState = LifeState.FOREGROUND
        else if (kind == Abi.LIFE_BACKGROUND) lifeState = LifeState.BACKGROUND
        val ev = LifeEvent(kind, taskId)
        if (lifeWaiters.isNotEmpty()) {
            lifeWaiters.removeFirst().resolve(Result.success(ev))
        } else {
            lifeQueue.addLast(ev)
        }
    }

    internal fun deliverSecret(request: Long, result: Result<ServiceDataReply>) {
        secretWaiters.remove(request)?.second?.resolve(result)
    }

    internal fun deliverFile(request: Long, result: Result<ServiceDataReply>) {
        fileWaiters.remove(request)?.second?.resolve(result)
    }

    internal fun deliverBg(request: Long, result: Result<Value>) {
        bgWaiters.remove(request)?.second?.resolve(result)
    }

    internal suspend fun platformMain(
        callId: Long,
        invoke: (Int, Any?, Any?, Any?) -> Unit,
    ) {
        val rootId = rootCallIdOf(callId)
        checkNotCancelled(callId)
        val number = ++nextRequest
        val waiter = Waiter<Unit>()
        val closureId = mainClosuresLock.withLock {
            val id = ++nextMainClosure
            mainClosures[id] = invoke
            id
        }
        platformMainWaiters[number] = Pair(rootId, waiter)
        val idBytes = ByteArray(8)
        for (i in 0 until 8) idBytes[i] = ((closureId ushr (i * 8)) and 0xffL).toByte()
        work.addLast(
            WorkItem(
                call = rootId,
                request = number,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_PLATFORM_MAIN.toDouble()),
                    Value.Number(rootId.toDouble()),
                    Value.Number(number.toDouble()),
                    Value.Number(0.0),
                ),
                body = idBytes,
                mainClosureId = closureId,
            )
        )
        awaitWaiter(callId, waiter)
    }

    internal fun deliverPlatformMain(request: Long, result: Result<Unit>) {
        platformMainWaiters.remove(request)?.second?.resolve(result)
    }

    internal fun takeMainClosure(closureId: Long): ((Int, Any?, Any?, Any?) -> Unit)? =
        mainClosuresLock.withLock { mainClosures.remove(closureId) }

    internal suspend fun keep(
        callId: Long,
        handle: Long,
        length: Int,
        raw: PlatformView,
    ): Kept {
        ensureTurnThread()
        checkNotCancelled(callId)
        val waiter = Waiter<Kept>()
        val existing = keeping[handle]
        if (existing != null) {
            existing.waiters.add(waiter)
        } else if (keeps.size < PlatformLimits.maxKeepsPerTurn) {
            keeps.add(handle)
            keeping[handle] = KeepEntry(length, raw, mutableListOf(waiter))
        } else {
            throw ExactError("E_MEMORY", "WebAssembly memory limit: Exact cannot keep another table")
        }
        return awaitWaiter(callId, waiter)
    }

    internal fun startCall(
        id: Long,
        app: App,
        source: String,
        args: List<Value>,
        tables: List<RawTable>,
    ) {
        val state = CallState(id)
        calls[id] = state
        val block: suspend () -> Value = {
            if (state.cancelled || !calls.containsKey(id)) Value.Unit
            else app.call(source, args, tables)
        }
        val completion = object : Continuation<Value> {
            override val context: CoroutineContext = callContextFor(id, state)
            override fun resumeWith(result: Result<Value>) {
                val removed = calls.remove(id)
                if (removed == null || removed.cancelled) return
                removed.cancel()
                result.fold(
                    onSuccess = { value ->
                        val item = when (value) {
                            is Value.Table -> WorkItem(
                                call = id,
                                request = null,
                                fields = mutableListOf(
                                    Value.Number(Abi.WORK_ANSWER_VIEW.toDouble()),
                                    Value.Number(id.toDouble()),
                                ),
                                tableBytes = value.bytes,
                            )
                            is Value.TableHandle -> WorkItem(
                                call = id,
                                request = null,
                                fields = mutableListOf(
                                    Value.Number(Abi.WORK_ANSWER_HANDLE.toDouble()),
                                    Value.Number(id.toDouble()),
                                    Value.Number(value.handle.toDouble()),
                                ),
                                answerHandle = value.handle,
                            )
                            is Value.KeptTable -> WorkItem(
                                call = id,
                                request = null,
                                fields = mutableListOf(
                                    Value.Number(Abi.WORK_ANSWER_HANDLE.toDouble()),
                                    Value.Number(id.toDouble()),
                                    Value.Number(value.kept.handle.toDouble()),
                                ),
                                answerHandle = value.kept.handle,
                                keptTable = value.kept,
                            )
                            is Value.AutoHeldTable -> WorkItem(
                                call = id,
                                request = null,
                                fields = mutableListOf(
                                    Value.Number(Abi.WORK_ANSWER_HANDLE.toDouble()),
                                    Value.Number(id.toDouble()),
                                    Value.Number(value.hold.handle.toDouble()),
                                ),
                                answerHandle = value.hold.handle,
                                autoHold = value.hold,
                            )
                            else -> WorkItem(
                                call = id,
                                request = null,
                                fields = mutableListOf(
                                    Value.Number(Abi.WORK_ANSWER.toDouble()),
                                    Value.Number(id.toDouble()),
                                    value,
                                ),
                            )
                        }
                        work.addLast(item)
                    },
                    onFailure = { error ->
                        when (error) {
                            is ExactError -> {
                                work.addLast(
                                    WorkItem(
                                        call = id,
                                        request = null,
                                        fields = mutableListOf(
                                            Value.Number(Abi.WORK_FAIL.toDouble()),
                                            Value.Number(id.toDouble()),
                                            Value.Text(error.code),
                                            Value.Text(error.message),
                                        ),
                                        body = null,
                                    )
                                )
                            }
                            is CallCancelledException -> {
                                work.addLast(
                                    WorkItem(
                                        call = id,
                                        request = null,
                                        fields = mutableListOf(
                                            Value.Number(Abi.WORK_FAIL.toDouble()),
                                            Value.Number(id.toDouble()),
                                            Value.Text("E_CANCELLED"),
                                            Value.Text("the call was cancelled"),
                                        ),
                                        body = null,
                                    )
                                )
                            }
                            else -> {
                                // Uncaught exceptions never cross JNI/Wasm; they fail this turn.
                                turnFailed = true
                            }
                        }
                    },
                )
            }
        }
        // `createCoroutine` intercepts the initial continuation through `LibraryDispatcher`.
        block.createCoroutine(completion).resume(Unit)
    }

    internal fun dropCall(id: Long) {
        val state = calls.remove(id)
        val workIter = work.iterator()
        while (workIter.hasNext()) {
            val item = workIter.next()
            if (item.call == id) {
                item.mainClosureId?.let { cid -> mainClosuresLock.withLock { mainClosures.remove(cid) } }
                workIter.remove()
            }
        }
        val stopped = ArrayList<Waiter<Http.Reply>>()
        val iter = replies.entries.iterator()
        while (iter.hasNext()) {
            val entry = iter.next()
            if (entry.value.call == id) {
                stopped.add(entry.value.waiter)
                iter.remove()
            }
        }
        val err = Result.failure<Http.Reply>(
            ExactError("E_NETWORK", "the call that sent it was dropped")
        )
        for (waiter in stopped) waiter.resolve(err)
        val dropErr = ExactError("E_CANCELLED", "the call was dropped")
        val tIter = timers.entries.iterator()
        while (tIter.hasNext()) {
            val e = tIter.next()
            if (e.value.first == id) { tIter.remove(); e.value.second.resolve(Result.failure(dropErr)) }
        }
        val sIter = secretWaiters.entries.iterator()
        while (sIter.hasNext()) {
            val e = sIter.next()
            if (e.value.first == id) { sIter.remove(); e.value.second.resolve(Result.failure(dropErr)) }
        }
        val fIter = fileWaiters.entries.iterator()
        while (fIter.hasNext()) {
            val e = fIter.next()
            if (e.value.first == id) { fIter.remove(); e.value.second.resolve(Result.failure(dropErr)) }
        }
        val bIter = bgWaiters.entries.iterator()
        while (bIter.hasNext()) {
            val e = bIter.next()
            if (e.value.first == id) { bIter.remove(); e.value.second.resolve(Result.failure(dropErr)) }
        }
        val pmIter = platformMainWaiters.entries.iterator()
        while (pmIter.hasNext()) {
            val e = pmIter.next()
            if (e.value.first == id) { pmIter.remove(); e.value.second.resolve(Result.failure(dropErr)) }
        }
        state?.cancel()
    }

    internal fun deliverReply(request: Long, result: Result<Http.Reply>) {
        val entry = replies.remove(request) ?: return
        entry.waiter.resolve(result)
    }

    internal fun deliverKept(handle: Long, ok: Boolean): Boolean {
        val entry = keeping.remove(handle)
        if (entry != null) {
            if (ok) {
                shared.addHolds(handle, entry.waiters.size)
                for (waiter in entry.waiters) {
                    val kept = Kept(shared, handle, entry.length, entry.raw)
                    // If the waiter was already cancelled, close `kept` at once so its hold releases.
                    if (!waiter.resolve(Result.success(kept))) {
                        kept.close()
                    }
                }
            } else {
                val err = Result.failure<Kept>(
                    ExactError("E_MEMORY", "Exact cannot keep another table")
                )
                for (waiter in entry.waiters) waiter.resolve(err)
            }
            return true
        }
        if (shared.consumeAutoKeepAck(handle)) {
            if (!ok) turnFailed = true
            return true
        }
        return false
    }

    private fun refuse(
        call: Long,
        request: Long?,
        code: String = "E_TOO_LARGE",
        why: String = "WebAssembly memory limit: payload exceeds 16 MiB batch limit",
    ) {
        if (request != null) {
            val err = ExactError(code, why)
            if (replies.containsKey(request)) {
                deliverReply(request, Result.failure(ExactError("E_NETWORK", why)))
            } else if (secretWaiters.containsKey(request)) {
                deliverSecret(request, Result.failure(err))
            } else if (fileWaiters.containsKey(request)) {
                deliverFile(request, Result.failure(err))
            } else if (bgWaiters.containsKey(request)) {
                deliverBg(request, Result.failure(err))
            } else if (platformMainWaiters.containsKey(request)) {
                deliverPlatformMain(request, Result.failure(err))
            }
        } else {
            work.addFirst(
                WorkItem(
                    call = call,
                    request = null,
                    fields = mutableListOf(
                        Value.Number(Abi.WORK_FAIL.toDouble()),
                        Value.Number(call.toDouble()),
                        Value.Text(code),
                        Value.Text(why),
                    ),
                    body = null,
                )
            )
        }
    }

    internal fun clearOnClose() {
        val activeCalls = calls.values.toList()
        calls.clear()
        for (state in activeCalls) state.cancel()

        val activeChildren = childCalls.values.toList()
        childCalls.clear()
        for (state in activeChildren) state.cancel()

        val pendingReplies = replies.values.toList()
        replies.clear()
        val cancelReply = Result.failure<Http.Reply>(CallCancelledException())
        for (entry in pendingReplies) entry.waiter.resolve(cancelReply)

        val pendingKeeps = keeping.values.toList()
        keeping.clear()
        val cancelKeep = Result.failure<Kept>(CallCancelledException())
        for (entry in pendingKeeps) {
            for (waiter in entry.waiters) waiter.resolve(cancelKeep)
        }
        val cancelUnit = Result.failure<Unit>(CallCancelledException())
        for (entry in timers.values.toList()) entry.second.resolve(cancelUnit)
        timers.clear()
        val cancelLife = Result.failure<LifeEvent>(CallCancelledException())
        while (lifeWaiters.isNotEmpty()) lifeWaiters.removeFirst().resolve(cancelLife)
        val cancelData = Result.failure<ServiceDataReply>(CallCancelledException())
        for (entry in secretWaiters.values.toList()) entry.second.resolve(cancelData)
        secretWaiters.clear()
        for (entry in fileWaiters.values.toList()) entry.second.resolve(cancelData)
        fileWaiters.clear()
        val cancelVal = Result.failure<Value>(CallCancelledException())
        for (entry in bgWaiters.values.toList()) entry.second.resolve(cancelVal)
        bgWaiters.clear()
        for (entry in platformMainWaiters.values.toList()) entry.second.resolve(cancelUnit)
        platformMainWaiters.clear()
        mainClosuresLock.withLock { mainClosures.clear() }

        work.clear()
        keeps.clear()
    }

    /**
     * Encodes outgoing work, chunking large bursts with `EXACT_AGAIN`. Native runtimes impose no
     * batch byte limit; WebAssembly enforces its 16 MiB linear-memory batch cap.
     */
    internal fun buildWork(recordsOut: ByteBuilder, viewsOut: MutableList<OutView>) {
        recordsOut.clear()
        viewsOut.clear()
        recordsOut.putByte(Abi.TAG_LIST)
        recordsOut.putIntLE(0)

        var count = 0
        val room = PlatformLimits.maxRecordsPerBatch
        val enforceBytes = PlatformLimits.enforceWasmByteLimit
        val maxBytes = PlatformLimits.maxBatchBytes
        val spare = 64

        shared.pollAutoHolds()
        val autoKeeps = shared.takePendingAutoKeeps()
        for (handle in autoKeeps) {
            appendControlRecord(Abi.WORK_KEEP, handle, recordsOut)
            count++
        }

        if (keeps.isNotEmpty()) {
            for (handle in keeps) {
                appendControlRecord(Abi.WORK_KEEP, handle, recordsOut)
                count++
            }
            keeps.clear()
        }

        var more = false
        var viewBytesTotal = 0
        var emittedWork = 0
        while (true) {
            if (emittedWork >= room) {
                if (work.isNotEmpty()) more = true
                break
            }
            val item = work.removeFirstOrNull() ?: break
            val start = recordsOut.size
            if (item.viewIndex != null) {
                item.fields[item.viewIndex] = if (item.body != null) {
                    Value.some(Value.Number(viewsOut.size.toDouble()))
                } else {
                    Value.none
                }
            } else if (item.request != null && item.timeout != null) {
                val place = if (item.body != null) {
                    Value.some(Value.Number(viewsOut.size.toDouble()))
                } else {
                    Value.none
                }
                item.fields.add(place)
                val encodedTimeout = when (val t = item.timeout) {
                    Http.Timeout.Idle -> Value.none
                    Http.Timeout.None -> Value.some(Value.Number(0.0))
                    is Http.Timeout.Milliseconds -> Value.some(Value.Number(t.ms.toDouble()))
                }
                item.fields.add(encodedTimeout)
            } else if (item.mainClosureId != null) {
                item.fields[3] = Value.Number(viewsOut.size.toDouble())
            } else if (item.tableBytes != null) {
                item.fields.add(Value.Number(viewsOut.size.toDouble()))
            }

            if (!Value.List(item.fields).tryEncode(recordsOut, 1)) {
                recordsOut.truncate(start)
                refuse(item.call, item.request, "E_TOO_DEEP", "value exceeds maximum nesting depth")
                continue
            }
            val viewLen = item.body?.size ?: item.tableBytes?.size ?: 0

            if (enforceBytes) {
                val itemBytes = (recordsOut.size - start) + viewLen
                if (5 + itemBytes + spare > maxBytes) {
                    recordsOut.truncate(start)
                    item.keptTable?.close()
                    refuse(item.call, item.request)
                    continue
                }
                if (count >= room || recordsOut.size + viewBytesTotal + viewLen + spare > maxBytes) {
                    recordsOut.truncate(start)
                    if (item.viewIndex != null) {
                        item.fields[item.viewIndex] = Value.none
                    } else if (item.request != null && item.timeout != null) {
                        item.fields.removeAt(item.fields.lastIndex)
                        item.fields.removeAt(item.fields.lastIndex)
                    } else if (item.mainClosureId != null) {
                        item.fields[3] = Value.Number(0.0)
                    } else if (item.tableBytes != null) {
                        item.fields.removeAt(item.fields.lastIndex)
                    }
                    work.addFirst(item)
                    more = true
                    break
                }
            }

            count++
            emittedWork++
            viewBytesTotal += viewLen
            if (item.body != null) {
                viewsOut.add(OutView(item.body, ownedTable = false, mainClosure = item.mainClosureId != null))
            } else if (item.tableBytes != null) {
                viewsOut.add(OutView(item.tableBytes, ownedTable = true))
            }
            // Close any passed-through Kept after writing `WORK_ANSWER_HANDLE` so `WORK_RELEASE`
            // follows it in this same batch without an extra turn.
            item.keptTable?.close()
        }

        val freeLimit = if (enforceBytes) (room - count).coerceAtLeast(0) else Int.MAX_VALUE
        val freed = shared.drainFree(freeLimit)
        for (handle in freed) {
            appendControlRecord(Abi.WORK_RELEASE, handle, recordsOut)
            count++
        }

        val ready = shared.endTurn()
        val reopen = !more && reopenRequested
        if (more || ready || reopen) {
            appendControlRecord(if (reopen) Abi.WORK_REOPEN else Abi.WORK_AGAIN, null, recordsOut)
            count++
        }

        recordsOut.patchIntLE(1, count)
    }
}

private fun appendControlRecord(kind: Int, handle: Long?, out: ByteBuilder) {
    out.putByte(Abi.TAG_LIST)
    if (handle != null) {
        out.putIntLE(2)
        out.putByte(Abi.TAG_NUMBER)
        out.putDoubleLE(kind.toDouble())
        out.putByte(Abi.TAG_NUMBER)
        out.putDoubleLE(handle.toDouble())
    } else {
        out.putIntLE(1)
        out.putByte(Abi.TAG_NUMBER)
        out.putDoubleLE(kind.toDouble())
    }
}

/** Encoded view metadata passed into [OpenSession.turn]. */
internal class IncomingView(
    val handle: Long,
    val length: Int,
    val raw: PlatformView,
)

/** One open library instance owned by Exact between `open` and `close`. */
internal class OpenSession(
    private val makeApp: (Boolean) -> App,
    internal val runtime: Runtime,
) {
    private var app: App? = null
    internal val recordsScratch = ByteBuilder(512)
    internal val viewsScratch = ArrayList<OutView>(4)

    /**
     * Executes one turn. Returns 0 on success (work encoded into [recordsScratch] and
     * [viewsScratch]), 1 on uncaught app exception, or 2 on malformed event batch.
     */
    fun turn(eventsReader: ByteReader, views: List<IncomingView>): Int {
        runtime.shared.beginTurn()
        runtime.shared.pollAutoHolds()
        val prevAfterFailure = pushAfterFailureFlag(runtime.afterFailure)
        try {
            val decoded = Value.decode(eventsReader) as? Value.List ?: run {
                runtime.shared.endTurn()
                return 2
            }
            for (record in decoded.items) {
                val fields = (record as? Value.List)?.items ?: run {
                    runtime.shared.endTurn()
                    return 2
                }
                if (!hear(fields, views)) {
                    runtime.shared.endTurn()
                    return 2
                }
            }

            runtime.lastTurnJobCount = runtime.dispatcher.drain(MAX_WAVES_PER_TURN) { runtime.turnFailed }
            runtime.shared.reapFinishedThreads()

            if (runtime.turnFailed) {
                runtime.shared.endTurn()
                return 1
            }

            runtime.buildWork(recordsScratch, viewsScratch)
            return 0
        } catch (_: Throwable) {
            runtime.shared.endTurn()
            return 1
        } finally {
            popAfterFailureFlag(prevAfterFailure)
            // Invalidate this turn's RawTable handles before returning and before any later close.
            runtime.currentTurn++
        }
    }

    fun close() {
        runtime.shared.beginClosing()
        try {
            runtime.clearOnClose()
        } catch (_: Throwable) {
        }

        // Notify the app after `currentTurn` is invalidated so it can signal background threads
        // and cancel stored continuations before we drain coroutines and wait for holds.
        val currentApp = app
        app = null
        if (currentApp != null) {
            try {
                currentApp.close()
            } catch (_: Throwable) {
                // Exceptions during close never cross back to Exact.
            }
        }

        // Run cancelled coroutines so their `finally` / `use` blocks close Kept handles, bounded
        // so an uncooperative coroutine cannot keep `close` from ending.
        for (turn in 0 until MAX_CLOSE_TURNS) {
            val batch = runtime.shared.takeQueued()
            if (batch.isEmpty()) break
            for (task in batch) {
                try {
                    task()
                } catch (_: Throwable) {
                }
            }
        }

        // Wait for every thread started through `exact.app.thread`, then release GC-managed
        // auto-holds (so unclosed Table<T> values never deadlock close), and wait until no thread
        // holds any explicit `Kept` table.
        runtime.shared.joinAllThreads()
        runtime.shared.releaseAllAutoHoldsOnClose()
        runtime.shared.waitForAllHoldsReleased { batch ->
            for (task in batch) {
                try {
                    task()
                } catch (_: Throwable) {
                }
            }
        }

        runtime.shared.markClosed()
    }

    private fun hear(fields: List<Value>, views: List<IncomingView>): Boolean {
        val kind = fields.firstOrNull()?.wholeInt ?: return false
        return when (kind) {
            Abi.EVENT_OPENED -> {
                if (fields.size != 2) return false
                val afterFailure = fields[1].bool ?: return false
                runtime.afterFailure = afterFailure
                val prev = pushAfterFailureFlag(afterFailure)
                try {
                    app = makeApp(afterFailure)
                } finally {
                    popAfterFailureFlag(prev)
                }
                true
            }
            Abi.EVENT_CALL -> {
                val currentApp = app ?: return false
                if (fields.size != 5) return false
                val id = fields[1].whole ?: return false
                val source = fields[2].text ?: return false
                val args = (fields[3] as? Value.List)?.items ?: return false
                val places = (fields[4] as? Value.List)?.items ?: return false
                val tables = ArrayList<RawTable>(places.size)
                for (placeVal in places) {
                    val place = placeVal.wholeInt ?: return false
                    if (place < 0 || place >= views.size) return false
                    val view = views[place]
                    tables.add(
                        RawTable(
                            runtime = runtime,
                            turn = runtime.currentTurn,
                            handle = view.handle,
                            length = view.length,
                            raw = view.raw,
                        )
                    )
                }
                runtime.startCall(id, currentApp, source, args, tables)
                true
            }
            Abi.EVENT_DROPPED -> {
                if (fields.size != 2) return false
                val id = fields[1].whole ?: return false
                runtime.dropCall(id)
                true
            }
            Abi.EVENT_REPLY -> {
                if (fields.size != 5) return false
                val request = fields[1].whole ?: return false
                val status = fields[2].wholeInt ?: return false
                if (status < 0 || status > 0xffff) return false
                val rawHeaders = (fields[3] as? Value.List)?.items ?: return false
                val headers = ArrayList<Http.Header>(rawHeaders.size)
                for (pair in rawHeaders) {
                    val items = (pair as? Value.List)?.items ?: return false
                    if (items.size != 2) return false
                    val name = items[0].text ?: return false
                    val value = items[1].text ?: return false
                    headers.add(Http.Header(name, value))
                }
                val place = fields[4].wholeInt ?: return false
                if (place < 0 || place >= views.size) return false
                val view = views[place]
                val body = view.raw.copyAll(view.handle, view.length) ?: return false
                runtime.deliverReply(request, Result.success(Http.Reply(status, headers, body)))
                true
            }
            Abi.EVENT_REPLY_FAILED -> {
                if (fields.size != 3) return false
                val request = fields[1].whole ?: return false
                val reason = fields[2].text ?: return false
                runtime.deliverReply(
                    request,
                    Result.failure(ExactError("E_NETWORK", reason)),
                )
                true
            }
            Abi.EVENT_KEPT -> {
                if (fields.size != 3) return false
                val handle = fields[1].whole ?: return false
                val ok = fields[2].bool ?: return false
                runtime.deliverKept(handle, ok)
            }
            Abi.EVENT_CLOCK -> {
                if (fields.size != 6) return false
                val ws = fields[1].whole ?: return false
                val wn = fields[2].whole ?: return false
                val ms = fields[3].whole ?: return false
                val mn = fields[4].whole ?: return false
                val words = (fields[5] as? Value.List)?.items ?: return false
                if (words.size != 8) return false
                val entropy = LongArray(8)
                for (i in 0 until 8) entropy[i] = words[i].whole ?: return false
                runtime.updateClock(ws, wn, ms, mn, entropy)
                true
            }
            Abi.EVENT_TIMER_FIRED -> {
                if (fields.size != 2) return false
                val tid = fields[1].whole ?: return false
                runtime.deliverTimerFired(tid)
                true
            }
            Abi.EVENT_LIFE -> {
                if (fields.size != 3) return false
                val k = fields[1].wholeInt ?: return false
                val tid = fields[2].whole ?: return false
                runtime.deliverLife(k, tid)
                true
            }
            Abi.EVENT_LIFE_TASK_RESULT -> fields.size == 7
            Abi.EVENT_SECRET_RESULT, Abi.EVENT_FILE_RESULT -> {
                if (fields.size != 7) return false
                val req = fields[1].whole ?: return false
                val ok = fields[2].bool ?: return false
                val optPlace = fields[3] as? Value.Option ?: return false
                var data: ByteArray? = null
                if (optPlace.value != null) {
                    val place = optPlace.value.wholeInt ?: return false
                    if (place < 0 || place >= views.size) return false
                    val view = views[place]
                    data = view.raw.copyAll(view.handle, view.length) ?: return false
                }
                val code = fields[5].text ?: return false
                val msg = fields[6].text ?: return false
                val res = if (ok) {
                    Result.success(ServiceDataReply(data, fields[4]))
                } else {
                    Result.failure(ExactError(code, msg))
                }
                if (kind == Abi.EVENT_SECRET_RESULT) runtime.deliverSecret(req, res)
                else runtime.deliverFile(req, res)
                true
            }
            Abi.EVENT_FILE_CHANGED -> fields.size == 4
            Abi.EVENT_BG_RESULT -> {
                if (fields.size != 6) return false
                val req = fields[1].whole ?: return false
                val ok = fields[2].bool ?: return false
                val code = fields[4].text ?: return false
                val msg = fields[5].text ?: return false
                val res = if (ok) Result.success(fields[3]) else Result.failure(ExactError(code, msg))
                runtime.deliverBg(req, res)
                true
            }
            Abi.EVENT_PLATFORM_MAIN_RESULT -> {
                if (fields.size != 5) return false
                val req = fields[1].whole ?: return false
                val ok = fields[2].bool ?: return false
                val code = fields[3].text ?: return false
                val msg = fields[4].text ?: return false
                val res = if (ok) Result.success(Unit) else Result.failure(ExactError(code, msg))
                runtime.deliverPlatformMain(req, res)
                true
            }
            Abi.EVENT_PACKAGE_RESULT, Abi.EVENT_PACKAGE_EVENT -> fields.size == 7
            Abi.EVENT_STREAM_DEMAND -> fields.size == 3
            else -> false
        }
    }
}
