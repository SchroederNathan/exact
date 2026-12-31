// Exact-held services for app.kt: test-clock timers/clock/random, app life, grants-checked
// secrets, test/app folders, and background work (LLP 1279 step 5).
package exact.app

import kotlin.coroutines.coroutineContext

enum class LifeState { FOREGROUND, BACKGROUND }

data class LifeEvent(val kind: Int, val taskId: Long = 0L)

data class ServiceDataReply(val data: ByteArray?, val meta: Value)

private suspend fun currentCall(): CallContext =
    coroutineContext[CallContext]
        ?: throw ExactError("E_THREAD", "Exact service calls must run inside a source call")

/** Sleeps following the host timer or `exact test` clock. */
suspend fun sleepMs(ms: Long) {
    val ctx = currentCall()
    val safe = if (ms < 0L) 0L else ms
    ctx.runtime.sleep(ctx.callId, safe / 1000L, (safe % 1000L) * 1_000_000L)
}

/** Current wall-clock milliseconds since Unix epoch following Exact's clock. */
suspend fun nowMs(): Long {
    val rt = currentCall().runtime
    return rt.wallSecs * 1000L + (rt.wallNanos / 1_000_000L)
}

/** Current monotonic nanoseconds since library open following Exact's clock. */
suspend fun monoNs(): Long {
    val rt = currentCall().runtime
    return rt.monoSecs * 1_000_000_000L + rt.monoNanos
}

/** Draws `count` cryptographically secure random bytes, which follow the test's seed in `exact test`. */
suspend fun randomBytes(count: Int): ByteArray {
    val random = currentCall().runtime.random
    if (!random.seeded) throw ExactError("E_RANDOM", "Exact gave this app no random seed")
    return random.bytes(count)
}

object Life {
    suspend fun state(): LifeState = currentCall().runtime.lifeState
    suspend fun nextEvent(): LifeEvent {
        val ctx = currentCall()
        return ctx.runtime.nextLifeEvent(ctx.callId)
    }
}

object Secrets {
    suspend fun read(key: String): ByteArray? {
        val ctx = currentCall()
        val reply = ctx.runtime.secretOp(ctx.callId, Abi.SECRET_READ, key, null, Value.List(emptyList()))
        return if (reply.meta.bool == true) reply.data ?: ByteArray(0) else null
    }

    suspend fun write(key: String, bytes: ByteArray) {
        val ctx = currentCall()
        ctx.runtime.secretOp(ctx.callId, Abi.SECRET_WRITE, key, bytes, Value.List(emptyList()))
    }

    suspend fun delete(key: String) {
        val ctx = currentCall()
        ctx.runtime.secretOp(ctx.callId, Abi.SECRET_DELETE, key, null, Value.List(emptyList()))
    }
}

object Files {
    data class Dirs(
        val data: String,
        val caches: String,
        val temp: String,
        val shared: String?,
        val assets: String?,
    )

    suspend fun dirs(): Dirs {
        val ctx = currentCall()
        val reply = ctx.runtime.fileOp(ctx.callId, Abi.FILE_DIRS, "", null, Value.Unit)
        val items = (reply.meta as? Value.List)?.items
            ?: throw ExactError("E_PROTOCOL", "invalid dirs reply")
        if (items.size != 5) throw ExactError("E_PROTOCOL", "invalid dirs reply length")
        val optStr = { v: Value -> if (v is Value.Option) v.value?.text else null }
        return Dirs(
            data = items[0].text ?: "",
            caches = items[1].text ?: "",
            temp = items[2].text ?: "",
            shared = optStr(items[3]),
            assets = optStr(items[4]),
        )
    }

    suspend fun asset(path: String): ByteArray {
        val ctx = currentCall()
        val reply = ctx.runtime.fileOp(ctx.callId, Abi.FILE_ASSET, path, null, Value.Unit)
        return reply.data ?: ByteArray(0)
    }
}

object Background {
    suspend fun availability(): Pair<String, String> {
        val ctx = currentCall()
        val value = ctx.runtime.bgOp(ctx.callId, Abi.BG_AVAILABILITY, "", Value.Unit)
        val items = (value as? Value.List)?.items
            ?: throw ExactError("E_PROTOCOL", "invalid background availability")
        if (items.size != 2) throw ExactError("E_PROTOCOL", "invalid availability length")
        return Pair(items[0].text ?: "", items[1].text ?: "")
    }
}
