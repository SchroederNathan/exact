package exact.android

import android.content.Context
import android.net.http.HttpEngine
import android.net.http.HttpException
import android.net.http.NetworkException
import android.net.http.UploadDataProvider
import android.net.http.UploadDataSink
import android.net.http.UrlRequest
import android.net.http.UrlResponseInfo
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.io.RandomAccessFile
import java.nio.ByteBuffer
import java.nio.channels.FileChannel
import java.nio.charset.StandardCharsets
import java.util.ArrayDeque
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference

private const val ENGINE_UPLOAD_WINDOW = 512L * 1024L
private const val ENGINE_UPLOAD_REFILL = 256L * 1024L
private const val ENGINE_PROGRESS_BYTES = 256L * 1024L
private const val ENGINE_PROGRESS_NS = 100_000_000L

/**
 * Isolated streaming `android.net.http.HttpEngine` pool (HTTP/3 + HTTP/2 multiplexing + Brotli +
 * full-duplex streaming uploads/downloads + zero-LOS direct-buffer chunk delivery, zero APK bytes)
 * for one opened compiled app library on API 34+ / API 31-33 S-ext >= 7 (LLP 1279, step 5b, P12).
 *
 * Kept in its own class so API 29-30 ART verification never resolves `android.net.http.*`.
 * Redirects are never followed by `HttpEngine`; `onRedirectReceived` captures the 3xx response and
 * cancels so Rust's `services/http` checks grants, strips cross-origin credentials, and drives the
 * next hop on this same pool.
 */
internal class PlatformLibraryHttpEngine(
    appContext: Context,
    private val poolCtx: Long,
    private val onEvent: LibraryHttpEvent,
    private val onRelease: LibraryHttpRelease,
    private val onProtocol: ((origin: String, protocol: String) -> Unit)? = null,
    private val idleTimeoutMs: Long = LIBRARY_HTTP_DEFAULT_IDLE_MS,
    private val onEventBuffer: LibraryHttpEventBuffer? = null,
) : LibraryHttpPool {
    private class ActiveRequest(
        val id: Long,
        val origin: String,
        val destFile: File?,
        val reportProgress: Boolean,
    ) {
        val cancelled = AtomicBoolean(false)
        val timedOut = AtomicBoolean(false)
        val finished = AtomicBoolean(false)
        val startLock = Any()
        var started = false
        val request = AtomicReference<UrlRequest?>(null)
        val timer = AtomicReference<ScheduledFuture<*>?>(null)
        @Volatile var streamUpload: StreamingUploadProvider? = null
        @Volatile var fileUpload: FileUploadProvider? = null
        val readLock = Any()
        var readBuf: ByteBuffer? = null
        var readInFlight = false
        var waitingForRead = false
        var pendingCredits = 0
        var stagedFile: File? = null
        var fileOut: FileOutputStream? = null
        var fileWriteActive = false
        var bytesWritten = 0L
        var lastProgBytes = 0L
        var lastProgNs = System.nanoTime()
        var expectedUncompressedLen = -1L
        var bytesRead = 0L
        var finalChunk: ByteArray? = null
        @Volatile var lastActivityNs: Long = System.nanoTime()
        @Volatile var redirectStatus: Int = 0
        @Volatile var redirectHeaders: ByteArray? = null

        fun cancelTimer() {
            timer.getAndSet(null)?.cancel(false)
        }

        fun closeStaged(delete: Boolean) {
            runCatching { fileOut?.close() }
            fileOut = null
            if (delete) {
                runCatching { stagedFile?.delete() }
                stagedFile = null
            }
        }
    }

    private val engine: HttpEngine = HttpEngine.Builder(appContext)
        .setEnableHttp2(true)
        .setEnableQuic(true)
        .setEnableBrotli(true)
        .setEnableHttpCache(HttpEngine.Builder.HTTP_CACHE_DISABLED, 0L)
        .build()

    private val callbackExecutor: ExecutorService = Executors.newFixedThreadPool(
        maxOf(4, Runtime.getRuntime().availableProcessors().coerceAtMost(8)),
    ) { r ->
        Thread(r, "ExactLibHttpCb").apply { isDaemon = true }
    }

    private val schedulerLock = Any()
    @Volatile private var scheduler: ScheduledExecutorService? = null

    private val refs = AtomicInteger(1)
    private val closed = AtomicBoolean(false)
    private val active = ConcurrentHashMap<Long, ActiveRequest>()
    private val readBufPool = ConcurrentLinkedQueue<ByteBuffer>()
    private val readBufPoolSize = AtomicInteger(0)

    private fun getScheduler(): ScheduledExecutorService? {
        scheduler?.let { return it }
        synchronized(schedulerLock) {
            if (closed.get()) return null
            scheduler?.let { return it }
            val created = Executors.newSingleThreadScheduledExecutor { r ->
                Thread(r, "ExactLibHttpTimer").apply { isDaemon = true }
            }
            scheduler = created
            return created
        }
    }

    private fun borrowReadBuf(): ByteBuffer {
        val reused = readBufPool.poll()
        if (reused != null) {
            readBufPoolSize.decrementAndGet()
            reused.clear()
            return reused
        }
        return ByteBuffer.allocateDirect(64 * 1024)
    }

    private fun returnReadBuf(buf: ByteBuffer) {
        if (!closed.get() && readBufPoolSize.incrementAndGet() <= 32) {
            buf.clear()
            readBufPool.offer(buf)
        } else {
            readBufPoolSize.decrementAndGet()
        }
    }

    private fun acquireRef(): Boolean {
        while (true) {
            val cur = refs.get()
            if (cur <= 0 || closed.get()) return false
            if (refs.compareAndSet(cur, cur + 1)) return true
        }
    }

    private fun releaseRef() {
        if (refs.decrementAndGet() == 0) {
            readBufPool.clear()
            synchronized(schedulerLock) {
                scheduler?.shutdownNow()
                scheduler = null
            }
            callbackExecutor.shutdown()
            // `HttpEngine.shutdown()` cannot run inside a callback thread and requires callbacks to
            // drain first; finish cleanly on a daemon thread before releasing `poolCtx`.
            val shutdownThread = Thread({
                runCatching { callbackExecutor.awaitTermination(2, TimeUnit.SECONDS) }
                callbackExecutor.shutdownNow()
                runCatching { engine.shutdown() }
                onRelease(poolCtx)
            }, "ExactLibHttpClose")
            shutdownThread.isDaemon = true
            shutdownThread.start()
        }
    }

    private fun emitProgress(id: Long, upload: Boolean, done: Long, total: Long) {
        onEvent(
            poolCtx,
            id,
            LIB_HTTP_EV_PROGRESS,
            if (upload) 0 else 1,
            encodeProgressTotal(total),
            done,
        )
    }

    private fun emitDirectChunk(id: Long, byteBuffer: ByteBuffer, len: Int, done: Boolean) {
        val extra = if (done) 1L else 0L
        val bufCb = onEventBuffer
        if (bufCb != null && byteBuffer.isDirect) {
            bufCb(poolCtx, id, LIB_HTTP_EV_CHUNK, 0, byteBuffer, byteBuffer.position(), len, extra)
            byteBuffer.position(byteBuffer.position() + len)
        } else {
            val chunk = ByteArray(len)
            byteBuffer.get(chunk)
            onEvent(poolCtx, id, LIB_HTTP_EV_CHUNK, 0, chunk, extra)
        }
    }

    private fun armTotalTimer(entry: ActiveRequest, delayMs: Long) {
        entry.cancelTimer()
        if (delayMs <= 0L || entry.finished.get() || entry.cancelled.get() || closed.get()) return
        val sched = getScheduler() ?: return
        try {
            val future = sched.schedule(
                {
                    if (!entry.finished.get() && !entry.cancelled.get() && entry.timedOut.compareAndSet(false, true)) {
                        entry.streamUpload?.abort()
                        cancelRequestSafe(entry)
                    }
                },
                delayMs,
                TimeUnit.MILLISECONDS,
            )
            entry.timer.set(future)
        } catch (_: RejectedExecutionException) {
        }
    }

    private fun armIdleTimer(entry: ActiveRequest, delayMs: Long) {
        entry.cancelTimer()
        if (delayMs <= 0L || entry.finished.get() || entry.cancelled.get() || closed.get()) return
        val sched = getScheduler() ?: return
        try {
            val future = sched.schedule(
                {
                    if (entry.finished.get() || entry.cancelled.get() || closed.get()) return@schedule
                    // Intentional slow-reader backpressure must not trip the network idle timer.
                    val pausedByReader = synchronized(entry.readLock) { entry.waitingForRead }
                    if (pausedByReader) {
                        entry.lastActivityNs = System.nanoTime()
                        armIdleTimer(entry, idleTimeoutMs)
                        return@schedule
                    }
                    val idleMs = (System.nanoTime() - entry.lastActivityNs) / 1_000_000L
                    val remaining = idleTimeoutMs - idleMs
                    if (remaining > 1L) {
                        armIdleTimer(entry, remaining)
                    } else if (entry.timedOut.compareAndSet(false, true)) {
                        entry.streamUpload?.abort()
                        cancelRequestSafe(entry)
                    }
                },
                delayMs,
                TimeUnit.MILLISECONDS,
            )
            entry.timer.set(future)
        } catch (_: RejectedExecutionException) {
        }
    }

    private fun cancelRequestSafe(entry: ActiveRequest) {
        synchronized(entry.startLock) {
            if (entry.started) {
                runCatching { entry.request.get()?.cancel() }
            }
        }
    }

    private fun classifyHttpEngineError(error: HttpException, timedOut: Boolean): Int {
        if (timedOut) return NET_ERR_TIMEOUT
        if (error is NetworkException) {
            return when (error.errorCode) {
                NetworkException.ERROR_HOSTNAME_NOT_RESOLVED -> NET_ERR_NAME_NOT_FOUND
                NetworkException.ERROR_TIMED_OUT,
                NetworkException.ERROR_CONNECTION_TIMED_OUT,
                -> NET_ERR_TIMEOUT
                NetworkException.ERROR_CONNECTION_REFUSED,
                NetworkException.ERROR_ADDRESS_UNREACHABLE,
                NetworkException.ERROR_INTERNET_DISCONNECTED,
                NetworkException.ERROR_CONNECTION_RESET,
                NetworkException.ERROR_CONNECTION_CLOSED,
                NetworkException.ERROR_NETWORK_CHANGED,
                -> NET_ERR_NO_CONNECTION
                NetworkException.ERROR_QUIC_PROTOCOL_FAILED -> NET_ERR_PROTOCOL
                else -> classifyNetError(error, false)
            }
        }
        return classifyNetError(error, false)
    }

    override fun start(
        id: Long,
        head: ByteBuffer,
        bodyKind: Int,
        body: ByteBuffer,
        bodyOffset: Long,
        bodyLength: Long,
        destKind: Int,
        destPath: ByteBuffer,
        timeoutKind: Int,
        timeoutMs: Long,
        writes: Boolean,
    ) {
        val parsed = decodeLibraryHead(head)
        val bodyBytes = if (bodyKind == LIB_HTTP_BODY_BYTES || bodyKind == LIB_HTTP_BODY_FILE) {
            copyByteBuffer(body)
        } else {
            ByteArray(0)
        }
        val destPathStr = if (destKind == LIB_HTTP_DEST_FILE) {
            String(copyByteBuffer(destPath), StandardCharsets.UTF_8)
        } else {
            ""
        }
        val reportProgress = (timeoutKind and LIB_HTTP_FLAG_REPORT_PROGRESS) != 0
        val rawTimeoutKind = timeoutKind and 0x7F
        if (!acquireRef()) return
        if (parsed == null) {
            try {
                deliverFailure(id, NET_ERR_INVALID_INPUT, "malformed HTTP request")
            } finally {
                releaseRef()
            }
            return
        }
        val destFile = if (destKind == LIB_HTTP_DEST_FILE) {
            if (destPathStr.isEmpty()) {
                try {
                    deliverFailure(id, NET_ERR_INVALID_INPUT, "missing download file path")
                } finally {
                    releaseRef()
                }
                return
            }
            File(destPathStr)
        } else {
            null
        }
        val origin = originKeyOf(parsed.url)
        val isIdle = rawTimeoutKind == 0
        val liveEntry = ActiveRequest(
            id = id,
            origin = origin,
            destFile = destFile,
            reportProgress = reportProgress,
        )

        var streamProvider: StreamingUploadProvider? = null
        var fileProvider: FileUploadProvider? = null

        if (bodyKind == LIB_HTTP_BODY_STREAM) {
            streamProvider = StreamingUploadProvider(
                knownLength = bodyLength,
                callbackExecutor = callbackExecutor,
                onWant = { want ->
                    if (!liveEntry.cancelled.get() && !liveEntry.finished.get() && !closed.get()) {
                        onEvent(poolCtx, id, LIB_HTTP_EV_BODY_WANT, 0, null, want)
                    }
                },
                onProgress = { sent, total ->
                    if (isIdle) liveEntry.lastActivityNs = System.nanoTime()
                    if (reportProgress && !liveEntry.cancelled.get() && !liveEntry.finished.get() && !closed.get()) {
                        emitProgress(id, true, sent, total)
                    }
                },
            )
            liveEntry.streamUpload = streamProvider
        } else if (bodyKind == LIB_HTTP_BODY_FILE) {
            val filePath = String(bodyBytes, StandardCharsets.UTF_8)
            val file = File(filePath)
            if (!file.isFile) {
                try {
                    deliverFailure(id, NET_ERR_INVALID_INPUT, "upload file does not exist: $filePath")
                } finally {
                    releaseRef()
                }
                return
            }
            try {
                fileProvider = FileUploadProvider(file, bodyOffset, bodyLength, writes) { sent, total ->
                    if (isIdle) liveEntry.lastActivityNs = System.nanoTime()
                    if (reportProgress && !liveEntry.cancelled.get() && !liveEntry.finished.get() && !closed.get()) {
                        emitProgress(id, true, sent, total)
                    }
                }
                liveEntry.fileUpload = fileProvider
            } catch (t: Throwable) {
                try {
                    deliverFailure(id, NET_ERR_INVALID_INPUT, t.message ?: "could not open upload file")
                } finally {
                    releaseRef()
                }
                return
            }
        }

        active[id] = liveEntry
        val readBuf = borrowReadBuf()
        synchronized(liveEntry.readLock) {
            liveEntry.readBuf = readBuf
        }

        fun tryReturnReadBuf() {
            val toReturn = synchronized(liveEntry.readLock) {
                if (liveEntry.finished.get() && !liveEntry.readInFlight) {
                    val b = liveEntry.readBuf
                    liveEntry.readBuf = null
                    b
                } else {
                    null
                }
            }
            if (toReturn != null) returnReadBuf(toReturn)
        }

        fun finishTerminal(block: () -> Unit) {
            if (!liveEntry.finished.compareAndSet(false, true)) return
            liveEntry.cancelTimer()
            liveEntry.streamUpload?.abort()
            runCatching { liveEntry.fileUpload?.close() }
            active.remove(id, liveEntry)
            synchronized(liveEntry.readLock) {
                liveEntry.waitingForRead = false
            }
            tryReturnReadBuf()
            try {
                if (!liveEntry.cancelled.get() && !closed.get()) {
                    block()
                } else {
                    liveEntry.closeStaged(delete = true)
                }
            } finally {
                releaseRef()
            }
        }

        val callback = object : UrlRequest.Callback {
            override fun onRedirectReceived(
                request: UrlRequest,
                info: UrlResponseInfo,
                newLocationUrl: String,
            ) {
                onProtocol?.invoke(origin, info.negotiatedProtocol)
                liveEntry.redirectStatus = info.httpStatusCode
                liveEntry.redirectHeaders = encodeLibraryHeaderEntries(info.headers.asList)
                request.cancel()
            }

            override fun onResponseStarted(request: UrlRequest, info: UrlResponseInfo) {
                if (isIdle) liveEntry.lastActivityNs = System.nanoTime()
                onProtocol?.invoke(origin, info.negotiatedProtocol)
                if (liveEntry.cancelled.get() || closed.get()) {
                    request.cancel()
                    return
                }
                val headersList = info.headers.asList
                var contentLen = -1L
                var encoded = false
                var chunked = false
                for (h in headersList) {
                    if (h.key.equals("content-length", ignoreCase = true)) {
                        contentLen = h.value.trim().toLongOrNull() ?: -1L
                    } else if (h.key.equals("content-encoding", ignoreCase = true)) {
                        encoded = true
                    } else if (h.key.equals("transfer-encoding", ignoreCase = true) &&
                        h.value.contains("chunked", ignoreCase = true)
                    ) {
                        chunked = true
                    }
                }
                if (!encoded && !chunked && contentLen >= 0L) {
                    liveEntry.expectedUncompressedLen = contentLen
                }
                if (destFile != null && info.httpStatusCode in 200..299) {
                    try {
                        destFile.parentFile?.mkdirs()
                        val part = File(destFile.parentFile, ".${destFile.name}.exact-part-$id-${System.nanoTime()}")
                        liveEntry.stagedFile = part
                        liveEntry.fileOut = FileOutputStream(part)
                        liveEntry.fileWriteActive = true
                    } catch (t: Throwable) {
                        liveEntry.closeStaged(delete = true)
                        request.cancel()
                        finishTerminal {
                            deliverFailure(id, NET_ERR_OTHER, t.message ?: "could not create download file")
                        }
                        return
                    }
                }
                onEvent(
                    poolCtx,
                    id,
                    LIB_HTTP_EV_HEAD,
                    info.httpStatusCode,
                    encodeLibraryHeaderEntries(headersList),
                    0L,
                )
                if (liveEntry.cancelled.get() || closed.get()) {
                    request.cancel()
                    return
                }
                val buf = synchronized(liveEntry.readLock) {
                    if (liveEntry.finished.get() || liveEntry.cancelled.get() || closed.get()) {
                        null
                    } else {
                        liveEntry.readInFlight = true
                        liveEntry.readBuf
                    }
                } ?: return
                buf.clear()
                request.read(buf)
            }

            override fun onReadCompleted(
                request: UrlRequest,
                info: UrlResponseInfo,
                byteBuffer: ByteBuffer,
            ) {
                synchronized(liveEntry.readLock) { liveEntry.readInFlight = false }
                if (isIdle) liveEntry.lastActivityNs = System.nanoTime()
                if (liveEntry.cancelled.get() || closed.get()) {
                    tryReturnReadBuf()
                    request.cancel()
                    return
                }
                byteBuffer.flip()
                val n = byteBuffer.remaining()
                if (destFile != null) {
                    if (liveEntry.fileWriteActive && n > 0) {
                        try {
                            val out = liveEntry.fileOut
                                ?: throw IOException("download output stream closed")
                            val ch = out.channel
                            while (byteBuffer.hasRemaining()) {
                                ch.write(byteBuffer)
                            }
                            liveEntry.bytesWritten += n
                            if (reportProgress) {
                                val now = System.nanoTime()
                                if (liveEntry.bytesWritten - liveEntry.lastProgBytes >= ENGINE_PROGRESS_BYTES ||
                                    now - liveEntry.lastProgNs >= ENGINE_PROGRESS_NS
                                ) {
                                    liveEntry.lastProgBytes = liveEntry.bytesWritten
                                    liveEntry.lastProgNs = now
                                    emitProgress(id, false, liveEntry.bytesWritten, liveEntry.expectedUncompressedLen)
                                }
                            }
                        } catch (t: Throwable) {
                            liveEntry.closeStaged(delete = true)
                            request.cancel()
                            finishTerminal {
                                deliverFailure(id, NET_ERR_OTHER, t.message ?: "failed writing download file")
                            }
                            return
                        }
                    }
                    byteBuffer.clear()
                    synchronized(liveEntry.readLock) { liveEntry.readInFlight = true }
                    request.read(byteBuffer)
                    return
                }
                if (n == 0) {
                    // Never park in waitingForRead when 0 bytes were emitted (e.g. decoder priming).
                    byteBuffer.clear()
                    synchronized(liveEntry.readLock) { liveEntry.readInFlight = true }
                    request.read(byteBuffer)
                    return
                }
                val prevFinal = liveEntry.finalChunk
                if (prevFinal != null) {
                    liveEntry.finalChunk = null
                    onEvent(poolCtx, id, LIB_HTTP_EV_CHUNK, 0, prevFinal, 0L)
                }
                liveEntry.bytesRead += n
                val atExpectedEof = liveEntry.expectedUncompressedLen >= 0L &&
                    liveEntry.bytesRead >= liveEntry.expectedUncompressedLen
                if (atExpectedEof && liveEntry.bytesRead == liveEntry.expectedUncompressedLen && n <= 64 * 1024) {
                    val chunk = ByteArray(n)
                    byteBuffer.get(chunk)
                    liveEntry.finalChunk = chunk
                } else {
                    emitDirectChunk(id, byteBuffer, n, done = false)
                }
                byteBuffer.clear()
                val continueNow = synchronized(liveEntry.readLock) {
                    if (liveEntry.cancelled.get() || liveEntry.finished.get() || closed.get()) {
                        false
                    } else if (atExpectedEof) {
                        liveEntry.readInFlight = true
                        true
                    } else if (liveEntry.pendingCredits > 0) {
                        liveEntry.pendingCredits -= 1
                        liveEntry.readInFlight = true
                        true
                    } else {
                        liveEntry.waitingForRead = true
                        false
                    }
                }
                if (continueNow) {
                    request.read(byteBuffer)
                } else {
                    tryReturnReadBuf()
                }
            }

            override fun onSucceeded(request: UrlRequest, info: UrlResponseInfo) {
                synchronized(liveEntry.readLock) { liveEntry.readInFlight = false }
                finishTerminal {
                    if (destFile != null) {
                        if (!liveEntry.fileWriteActive) {
                            onEvent(poolCtx, id, LIB_HTTP_EV_FILE_DONE, 0, null, 0L)
                            return@finishTerminal
                        }
                        val part = liveEntry.stagedFile
                        try {
                            liveEntry.fileOut?.flush()
                            runCatching { liveEntry.fileOut?.fd?.sync() }
                            liveEntry.fileOut?.close()
                            liveEntry.fileOut = null
                            if (part != null) {
                                atomicMoveFile(part, destFile)
                                liveEntry.stagedFile = null
                            }
                            if (reportProgress) {
                                val total = if (liveEntry.expectedUncompressedLen >= 0L) {
                                    liveEntry.expectedUncompressedLen
                                } else {
                                    liveEntry.bytesWritten
                                }
                                emitProgress(id, false, liveEntry.bytesWritten, total)
                            }
                            onEvent(poolCtx, id, LIB_HTTP_EV_FILE_DONE, 0, null, liveEntry.bytesWritten)
                        } catch (t: Throwable) {
                            liveEntry.closeStaged(delete = true)
                            deliverFailure(id, NET_ERR_OTHER, t.message ?: "failed finalizing download file")
                        }
                    } else {
                        val trailing = liveEntry.finalChunk
                        liveEntry.finalChunk = null
                        onEvent(poolCtx, id, LIB_HTTP_EV_CHUNK, 0, trailing, 1L)
                    }
                }
            }

            override fun onFailed(
                request: UrlRequest,
                info: UrlResponseInfo?,
                error: HttpException,
            ) {
                synchronized(liveEntry.readLock) { liveEntry.readInFlight = false }
                finishTerminal {
                    liveEntry.closeStaged(delete = true)
                    val timedOut = liveEntry.timedOut.get()
                    val msg = if (timedOut) {
                        "The request timed out."
                    } else {
                        error.message ?: "HTTP request failed"
                    }
                    deliverFailure(id, classifyHttpEngineError(error, timedOut), msg)
                }
            }

            override fun onCanceled(request: UrlRequest, info: UrlResponseInfo?) {
                synchronized(liveEntry.readLock) { liveEntry.readInFlight = false }
                finishTerminal {
                    liveEntry.closeStaged(delete = true)
                    val rStatus = liveEntry.redirectStatus
                    if (rStatus != 0) {
                        onEvent(
                            poolCtx,
                            id,
                            LIB_HTTP_EV_HEAD,
                            rStatus,
                            liveEntry.redirectHeaders ?: ByteArray(0),
                            0L,
                        )
                        onEvent(poolCtx, id, LIB_HTTP_EV_CHUNK, 0, null, 1L)
                    } else if (liveEntry.timedOut.get()) {
                        deliverFailure(id, NET_ERR_TIMEOUT, "The request timed out.")
                    }
                }
            }
        }

        try {
            val builder = engine.newUrlRequestBuilder(parsed.url, callbackExecutor, callback)
                .setHttpMethod(parsed.method)
                .setPriority(UrlRequest.REQUEST_PRIORITY_MEDIUM)

            var hasContentType = false
            for ((k, v) in parsed.headers) {
                if (k.equals("content-type", ignoreCase = true)) hasContentType = true
                builder.addHeader(k, v)
            }
            when {
                streamProvider != null -> {
                    if (!hasContentType) builder.addHeader("Content-Type", "application/octet-stream")
                    builder.setUploadDataProvider(streamProvider, callbackExecutor)
                }
                fileProvider != null -> {
                    if (!hasContentType) builder.addHeader("Content-Type", "application/octet-stream")
                    builder.setUploadDataProvider(fileProvider, callbackExecutor)
                }
                bodyBytes.isNotEmpty() || writes -> {
                    if (!hasContentType) builder.addHeader("Content-Type", "application/octet-stream")
                    builder.setUploadDataProvider(
                        OneShotUploadProvider(bodyBytes, writes) { sent, total ->
                            if (isIdle) liveEntry.lastActivityNs = System.nanoTime()
                            if (reportProgress && total > 0L && !liveEntry.cancelled.get() && !liveEntry.finished.get()) {
                                emitProgress(id, true, sent, total)
                            }
                        },
                        callbackExecutor,
                    )
                }
            }

            val req = builder.build()
            liveEntry.request.set(req)
            val shouldStart = synchronized(liveEntry.startLock) {
                if (liveEntry.cancelled.get() || closed.get()) {
                    false
                } else {
                    liveEntry.started = true
                    true
                }
            }
            if (!shouldStart) {
                runCatching { fileProvider?.close() }
                active.remove(id, liveEntry)
                synchronized(liveEntry.readLock) { liveEntry.finished.set(true) }
                tryReturnReadBuf()
                releaseRef()
                return
            }
            when (rawTimeoutKind) {
                0 -> armIdleTimer(liveEntry, idleTimeoutMs)
                2 -> armTotalTimer(liveEntry, timeoutMs.coerceAtLeast(1L))
            }
            req.start()
        } catch (t: Throwable) {
            finishTerminal {
                deliverFailure(id, classifyNetError(t, false), t.message ?: "HTTP request refused")
            }
        }
    }

    override fun readNext(id: Long) {
        val entry = active[id] ?: return
        val bufToRead = synchronized(entry.readLock) {
            if (entry.cancelled.get() || entry.finished.get() || closed.get()) {
                null
            } else if (entry.waitingForRead && entry.readBuf != null) {
                entry.waitingForRead = false
                entry.readInFlight = true
                entry.readBuf
            } else {
                entry.pendingCredits += 1
                null
            }
        }
        if (bufToRead != null) {
            entry.lastActivityNs = System.nanoTime()
            runCatching { entry.request.get()?.read(bufToRead) }
                .onFailure {
                    synchronized(entry.readLock) { entry.readInFlight = false }
                }
        }
    }

    override fun pushBody(id: Long, data: ByteBuffer, eof: Boolean) {
        val entry = active[id] ?: return
        val bytes = copyByteBuffer(data)
        entry.streamUpload?.push(bytes, eof)
    }

    private fun deliverFailure(id: Long, errKind: Int, message: String) {
        onEvent(
            poolCtx,
            id,
            LIB_HTTP_EV_FAILED,
            errKind,
            message.toByteArray(StandardCharsets.UTF_8),
            0L,
        )
    }

    override fun cancel(id: Long) {
        val entry = active.remove(id) ?: return
        entry.cancelled.set(true)
        entry.cancelTimer()
        entry.streamUpload?.abort()
        cancelRequestSafe(entry)
    }

    override fun close() {
        if (!closed.compareAndSet(false, true)) return
        val entries = ArrayList<ActiveRequest>()
        for (entry in active.values) entries.add(entry)
        active.clear()
        for (entry in entries) {
            entry.cancelled.set(true)
            entry.cancelTimer()
            entry.streamUpload?.abort()
            cancelRequestSafe(entry)
        }
        releaseRef()
    }
}

private class OneShotUploadProvider(
    private val bytes: ByteArray,
    private val writes: Boolean,
    private val onProgress: (sent: Long, total: Long) -> Unit,
) : UploadDataProvider() {
    private val chunkedEmpty = writes && bytes.isEmpty()
    private var offset = 0
    private var lastProgBytes = 0L
    private var lastProgNs = System.nanoTime()

    override fun getLength(): Long = if (chunkedEmpty) -1L else bytes.size.toLong()

    override fun read(uploadDataSink: UploadDataSink, byteBuffer: ByteBuffer) {
        if (chunkedEmpty) {
            onProgress(0L, 0L)
            uploadDataSink.onReadSucceeded(true)
            return
        }
        val count = minOf(byteBuffer.remaining(), bytes.size - offset)
        if (count > 0) {
            byteBuffer.put(bytes, offset, count)
            offset += count
            val now = System.nanoTime()
            if (offset == bytes.size ||
                offset.toLong() - lastProgBytes >= ENGINE_PROGRESS_BYTES ||
                now - lastProgNs >= ENGINE_PROGRESS_NS
            ) {
                lastProgBytes = offset.toLong()
                lastProgNs = now
                onProgress(offset.toLong(), bytes.size.toLong())
            }
        }
        uploadDataSink.onReadSucceeded(false)
    }

    override fun rewind(uploadDataSink: UploadDataSink) {
        if (writes) {
            uploadDataSink.onRewindError(IOException("write request cannot be retried"))
        } else {
            offset = 0
            lastProgBytes = 0L
            uploadDataSink.onRewindSucceeded()
        }
    }
}

private class StreamingUploadProvider(
    private val knownLength: Long,
    private val callbackExecutor: ExecutorService,
    private val onWant: (Long) -> Unit,
    private val onProgress: (sent: Long, total: Long) -> Unit,
) : UploadDataProvider() {
    private val lock = Any()
    private val queue = ArrayDeque<ByteArray>()
    private var frontOffset = 0
    private var queuedBytes = 0L
    private var creditOutstanding = 0L
    private var initializedWant = false
    private var sentBytes = 0L
    private var lastProgBytes = 0L
    private var lastProgNs = System.nanoTime()
    private var eof = false
    private var aborted = false
    private var waitingSink: UploadDataSink? = null
    private var waitingBuf: ByteBuffer? = null

    override fun getLength(): Long = if (knownLength >= 0L) knownLength else -1L

    fun push(bytes: ByteArray, isEof: Boolean) {
        var sinkToWake: UploadDataSink? = null
        var bufToWake: ByteBuffer? = null
        synchronized(lock) {
            if (aborted) return
            if (bytes.isNotEmpty()) {
                queue.addLast(bytes)
                queuedBytes += bytes.size.toLong()
            }
            if (isEof) eof = true
            if (waitingSink != null && (queue.isNotEmpty() || eof)) {
                sinkToWake = waitingSink
                bufToWake = waitingBuf
                waitingSink = null
                waitingBuf = null
            }
        }
        val s = sinkToWake
        val b = bufToWake
        if (s != null && b != null) {
            // Offload sink completion onto callbackExecutor so library threads never run Cronet I/O.
            try {
                callbackExecutor.execute { drainInto(s, b) }
            } catch (_: RejectedExecutionException) {
                runCatching { s.onReadError(IOException("upload pool closed")) }
            }
        }
    }

    fun abort() {
        val sinkToFail = synchronized(lock) {
            aborted = true
            queue.clear()
            queuedBytes = 0L
            val s = waitingSink
            waitingSink = null
            waitingBuf = null
            s
        }
        if (sinkToFail != null) {
            try {
                callbackExecutor.execute {
                    runCatching { sinkToFail.onReadError(IOException("upload cancelled")) }
                }
            } catch (_: RejectedExecutionException) {
                runCatching { sinkToFail.onReadError(IOException("upload cancelled")) }
            }
        }
    }

    override fun read(uploadDataSink: UploadDataSink, byteBuffer: ByteBuffer) {
        drainInto(uploadDataSink, byteBuffer)
    }

    private fun drainInto(sink: UploadDataSink, buf: ByteBuffer) {
        var askWant = 0L
        var doneFinal = false
        var shouldComplete = false
        var failErr: IOException? = null
        var reportSent = -1L
        synchronized(lock) {
            if (aborted) {
                failErr = IOException("upload cancelled")
            } else {
                var moved = 0L
                while (buf.hasRemaining() && queue.isNotEmpty()) {
                    val head = queue.first()
                    val avail = head.size - frontOffset
                    val take = minOf(buf.remaining(), avail)
                    buf.put(head, frontOffset, take)
                    frontOffset += take
                    queuedBytes -= take.toLong()
                    moved += take.toLong()
                    if (frontOffset >= head.size) {
                        queue.removeFirst()
                        frontOffset = 0
                    }
                }
                if (moved > 0L) {
                    sentBytes += moved
                    creditOutstanding = (creditOutstanding - moved).coerceAtLeast(0L)
                    val now = System.nanoTime()
                    if (sentBytes - lastProgBytes >= ENGINE_PROGRESS_BYTES ||
                        now - lastProgNs >= ENGINE_PROGRESS_NS ||
                        (eof && queue.isEmpty())
                    ) {
                        lastProgBytes = sentBytes
                        lastProgNs = now
                        reportSent = sentBytes
                    }
                }
                if (!eof && (!initializedWant || creditOutstanding <= ENGINE_UPLOAD_REFILL)) {
                    initializedWant = true
                    askWant = (ENGINE_UPLOAD_WINDOW - creditOutstanding).coerceAtLeast(0L)
                    creditOutstanding += askWant
                }
                if (buf.position() > 0) {
                    shouldComplete = true
                    doneFinal = knownLength < 0L && eof && queue.isEmpty()
                } else if (eof) {
                    shouldComplete = true
                    doneFinal = knownLength < 0L
                    reportSent = sentBytes
                } else {
                    waitingSink = sink
                    waitingBuf = buf
                }
            }
        }
        if (askWant > 0L) {
            onWant(askWant)
        }
        if (reportSent >= 0L) {
            onProgress(reportSent, knownLength)
        }
        if (failErr != null) {
            sink.onReadError(failErr!!)
        } else if (shouldComplete) {
            sink.onReadSucceeded(doneFinal)
        }
    }

    override fun rewind(uploadDataSink: UploadDataSink) {
        uploadDataSink.onRewindError(IOException("streaming upload cannot be rewound"))
    }
}

private class FileUploadProvider(
    file: File,
    offset: Long,
    length: Long,
    private val writes: Boolean,
    private val onProgress: (sent: Long, total: Long) -> Unit,
) : UploadDataProvider() {
    private val raf = RandomAccessFile(file, "r")
    private val channel: FileChannel = raf.channel
    private val fileSize = channel.size()
    private val startPos: Long
    private val totalLen: Long
    private var pos: Long
    private var remaining: Long
    private var sent = 0L
    private var lastProgBytes = 0L
    private var lastProgNs = System.nanoTime()

    init {
        if (offset < 0L || offset > fileSize) {
            close()
            throw IOException("upload file offset out of range")
        }
        val avail = fileSize - offset
        if (length >= 0L && length > avail) {
            close()
            throw IOException("upload file length out of range")
        }
        startPos = offset
        totalLen = if (length >= 0L) length else avail
        pos = startPos
        remaining = totalLen
    }

    override fun getLength(): Long = totalLen

    override fun read(uploadDataSink: UploadDataSink, byteBuffer: ByteBuffer) {
        try {
            if (remaining <= 0L) {
                onProgress(sent, totalLen)
                uploadDataSink.onReadSucceeded(false)
                return
            }
            val origLimit = byteBuffer.limit()
            val maxRead = minOf(byteBuffer.remaining().toLong(), remaining).toInt()
            byteBuffer.limit(byteBuffer.position() + maxRead)
            val n = channel.read(byteBuffer, pos)
            byteBuffer.limit(origLimit)
            if (n < 0) {
                uploadDataSink.onReadError(IOException("unexpected EOF reading upload file"))
                return
            }
            pos += n
            remaining -= n
            sent += n
            val now = System.nanoTime()
            if (remaining == 0L ||
                sent - lastProgBytes >= ENGINE_PROGRESS_BYTES ||
                now - lastProgNs >= ENGINE_PROGRESS_NS
            ) {
                lastProgBytes = sent
                lastProgNs = now
                onProgress(sent, totalLen)
            }
            uploadDataSink.onReadSucceeded(false)
        } catch (t: Throwable) {
            uploadDataSink.onReadError(if (t is Exception) t else IOException(t))
        }
    }

    override fun rewind(uploadDataSink: UploadDataSink) {
        if (writes) {
            uploadDataSink.onRewindError(IOException("write request cannot be retried"))
        } else {
            pos = startPos
            remaining = totalLen
            sent = 0L
            lastProgBytes = 0L
            uploadDataSink.onRewindSucceeded()
        }
    }

    override fun close() {
        runCatching { channel.close() }
        runCatching { raf.close() }
    }
}
