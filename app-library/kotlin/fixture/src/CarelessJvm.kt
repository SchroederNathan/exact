// JVM-only Careless platform calls, test probes, codec roundtrip, and fault-recovery tests.
package exact.notes

import exact.app.ExactError
import exact.app.Http
import exact.app.Kept
import exact.app.Platform
import exact.app.PlatformKind
import exact.app.RawTable
import exact.app.Value
import exact.app.byteLength
import exact.app.fork
import exact.app.getByte
import exact.app.thread
import exact.app.yieldTurn
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import kotlin.coroutines.resume
import kotlin.coroutines.suspendCoroutine

internal class CarelessPlatformState {
    val closing = AtomicBoolean(false)
    val bgEntered = AtomicBoolean(false)

    fun markClosing() {
        closing.set(true)
    }
}

internal fun carelessRecordReadAtClose(ok: Boolean) {
    TestProbes.setReadAtClose(ok)
}

private fun verifyKeptBytes(kept: Kept, expected: Byte): Boolean = kept.read { buf ->
    val len = buf.byteLength
    if (len == 0) return@read false
    for (i in 0 until len) {
        if (buf.getByte(i) != expected) return@read false
    }
    true
}

internal suspend fun carelessPlatformCall(
    state: CarelessPlatformState,
    source: String,
    args: List<Value>,
    tables: List<RawTable>,
): Value {
    return when (source) {
        "bg kept thread" -> {
            // Raw Java Thread reading a Kept inside `use` while the coroutine awaits via
            // `suspendCoroutine`, so `liveCalls > 0` during `close()`.
            tables[0].keep().use { kept ->
                suspendCoroutine<Value> { cont ->
                    val t = Thread {
                        state.bgEntered.set(true)
                        var ok = true
                        while (!state.closing.get()) {
                            ok = ok && verifyKeptBytes(kept, 0x5a.toByte())
                        }
                        repeat(500) {
                            ok = ok && verifyKeptBytes(kept, 0x5a.toByte())
                        }
                        TestProbes.recordBgDone(ok)
                        cont.resume(Value.Bool(ok))
                    }
                    t.isDaemon = true
                    t.start()
                }
            }
        }

        "bg kept detached" -> {
            // Detached raw Thread reading Kept until close, paired with `spin uncooperative`.
            val kept = tables[0].keep()
            val t = Thread {
                kept.use { k ->
                    state.bgEntered.set(true)
                    var ok = true
                    while (!state.closing.get()) {
                        ok = ok && verifyKeptBytes(k, 0x5a.toByte())
                    }
                    repeat(500) {
                        ok = ok && verifyKeptBytes(k, 0x5a.toByte())
                    }
                    TestProbes.recordBgDone(ok)
                }
            }
            t.isDaemon = true
            t.start()
            Value.Unit
        }

        "bg entered" -> Value.Bool(state.bgEntered.get())
        "direct buffer checks" -> {
            val t = tables[0]
            val props = t.read { buf ->
                val rangeOk = t.readRange(10, 26) { sub ->
                    sub.isDirect && sub.isReadOnly && sub.remaining() == 16 && sub.get(0) == buf.get(10)
                }
                listOf(Value.Bool(buf.isDirect), Value.Bool(buf.isReadOnly), Value.Bool(rangeOk))
            }
            Value.Record(props)
        }

        "read on thread" -> {
            val t = tables[0]
            val len = thread { t.read { it.byteLength } }
            Value.Number(len.toDouble())
        }

        "quick thread" -> {
            val v = thread { 42 }
            Value.Number(v.toDouble())
        }

        "thread panic" -> {
            thread<Int> { throw RuntimeException("boom") }
            Value.Unit
        }

        "thread exact error" -> {
            thread<Int> { throw ExactError.code("E_CUSTOM", "from thread") }
            Value.Unit
        }

        "platform main" -> {
            val caller = Thread.currentThread()
            val (onUi, isAndroid, hasLoader, hasAct) = Platform.mainThread { handles ->
                val isOther = Thread.currentThread() !== caller
                arrayOf(
                    isOther,
                    handles.kind == PlatformKind.ANDROID,
                    handles.classLoader != null,
                    handles.rawActivity != null,
                )
            }
            Value.Record(
                listOf(
                    Value.Bool(onUi),
                    Value.Bool(isAndroid),
                    Value.Bool(hasLoader),
                    Value.Bool(hasAct),
                )
            )
        }

        "thread checks" -> {
            val entryThread = Thread.currentThread()
            val helperThread = suspendHelper()
            yieldTurn()
            val afterYieldThread = Thread.currentThread()
            val childThread = fork { Thread.currentThread() }.await()
            Http.get("https://notes.test/").send()
            val afterHttpThread = Thread.currentThread()
            val workerThread = thread { Thread.currentThread() }
            val afterWorkerThread = Thread.currentThread()
            // Raw foreign Thread resuming a `suspendCoroutine` continuation must wake Exact and
            // resume on Exact's turn thread through `LibraryDispatcher`.
            var foreignThread: Thread? = null
            val fromForeign = suspendCoroutine<Boolean> { cont ->
                val t = Thread {
                    foreignThread = Thread.currentThread()
                    cont.resume(true)
                }
                t.isDaemon = true
                t.start()
            }
            val afterForeignThread = Thread.currentThread()
            Value.Record(
                listOf(
                    Value.Bool(helperThread === entryThread),
                    Value.Bool(afterYieldThread === entryThread),
                    Value.Bool(childThread === entryThread),
                    Value.Bool(afterHttpThread === entryThread),
                    Value.Bool(workerThread !== entryThread),
                    Value.Bool(afterWorkerThread === entryThread),
                    Value.Bool(fromForeign && foreignThread !== entryThread),
                    Value.Bool(afterForeignThread === entryThread),
                )
            )
        }

        "throw npe" -> {
            val x: String? = null
            @Suppress("UNNECESSARY_NOT_NULL_ASSERTION")
            Value.Number(x!!.length.toDouble())
        }

        "throw soe" -> {
            Value.Number(recurseForever(0).toDouble())
        }

        else -> throw ExactError.code("E_ARGUMENTS", source)
    }
}

private suspend fun suspendHelper(): Thread = Thread.currentThread()

private fun recurseForever(n: Int): Int {
    val next = if (n < 0) 0 else recurseForever(n + 1)
    return next + 1
}

/** Static probes called from `exact_kotlin_jni.c` in tests only. Not part of `exact.app`. */
object TestProbes {
    private val readAtClose = AtomicInteger(-1)
    private val bgStatus = AtomicInteger(0)

    internal fun setReadAtClose(ok: Boolean) {
        readAtClose.set(if (ok) 1 else 0)
    }

    @JvmStatic
    fun takeReadAtClose(): Int = readAtClose.getAndSet(-1)

    @JvmStatic
    fun resetBgStatus() {
        bgStatus.set(0)
    }

    internal fun recordBgDone(ok: Boolean) {
        bgStatus.set(if (ok) 2 else 1)
    }

    @JvmStatic
    fun loadBgStatus(): Int = bgStatus.get()

    @JvmStatic
    fun valueRoundtrip(input: ByteArray): ByteArray? {
        val decoded = Value.decode(input) ?: return null
        return decoded.encoded()
    }

    @JvmStatic
    fun valueEncodeSample(): ByteArray {
        val sample = Value.Record(
            listOf(
                Value.Number(-1.5),
                Value.Bool(true),
                Value.Text("héllo"),
                Value.Unit,
                Value.none,
                Value.some(Value.List(listOf(Value.Text(""), Value.Number(9e15)))),
            )
        )
        return sample.encoded()
    }

    /**
     * Exercises both cold and JIT-compiled `NullPointerException` (implicit null check SIGSEGV
     * on HotSpot) and `StackOverflowError` (stack guard-page SIGSEGV on HotSpot), returning 0 if
     * all four recover cleanly.
     */
    @JvmStatic
    fun checkJniBridgePrivate(): Int {
        val bridge = Class.forName("exact.app.JniBridge")
        val wake = bridge.getDeclaredMethod(
            "nativeWake",
            Long::class.javaPrimitiveType,
            Long::class.javaPrimitiveType,
            Long::class.javaPrimitiveType,
        )
        if (!java.lang.reflect.Modifier.isPrivate(wake.modifiers)) return 1
        val open = bridge.getDeclaredMethod(
            "openWithLoader",
            String::class.java,
            ClassLoader::class.java,
            Long::class.javaPrimitiveType,
            Long::class.javaPrimitiveType,
            Long::class.javaPrimitiveType,
        )
        if (!java.lang.reflect.Modifier.isPrivate(open.modifiers)) return 2
        val session = Class.forName("exact.app.JniSession")
        val turn = session.getDeclaredMethod(
            "turn",
            java.nio.ByteBuffer::class.java,
            LongArray::class.java,
            Array<java.nio.ByteBuffer>::class.java,
        )
        if (!java.lang.reflect.Modifier.isPrivate(turn.modifiers)) return 3
        val release = session.getDeclaredMethod("release")
        if (!java.lang.reflect.Modifier.isPrivate(release.modifiers)) return 4
        val close = session.getDeclaredMethod("close")
        if (!java.lang.reflect.Modifier.isPrivate(close.modifiers)) return 5
        return 0
    }

    private val loaderHits = AtomicInteger(0)

    @JvmStatic
    fun makeCountingClassLoader(): ClassLoader {
        val parent = TestProbes::class.java.classLoader
        return object : ClassLoader(parent) {
            override fun loadClass(name: String, resolve: Boolean): Class<*> {
                loaderHits.incrementAndGet()
                return super.loadClass(name, resolve)
            }
        }
    }

    @JvmStatic
    fun countingClassLoaderHits(): Int = loaderHits.get()

    @JvmStatic
    fun recoverFaults(warmupIterations: Int): Int {
        // 1. Cold NullPointerException.
        var caughtColdNpe = false
        try {
            derefLength(null)
        } catch (_: NullPointerException) {
            caughtColdNpe = true
        }
        if (!caughtColdNpe) return 1

        // 2. Warm `derefLength` so C1/C2 compiles an implicit null check (hardware SIGSEGV trap),
        // then trigger NullPointerException again.
        var sink = 0
        for (i in 0 until warmupIterations) {
            sink += derefLength("exact")
        }
        if (sink == 0 && warmupIterations > 0) return 2
        var caughtHotNpe = false
        try {
            derefLength(null)
        } catch (_: NullPointerException) {
            caughtHotNpe = true
        }
        if (!caughtHotNpe) return 3

        // 3. Cold StackOverflowError.
        var caughtColdSoe = false
        try {
            sink += recurseForever(0)
        } catch (_: StackOverflowError) {
            caughtColdSoe = true
        }
        if (!caughtColdSoe) return 4

        // 4. Repeat StackOverflowError to verify HotSpot re-guards the stack yellow/red zones.
        var caughtSecondSoe = false
        try {
            sink += recurseForever(0)
        } catch (_: StackOverflowError) {
            caughtSecondSoe = true
        }
        if (!caughtSecondSoe) return 5

        return 0
    }

    private fun derefLength(s: String?): Int = s!!.length
}
