package exact.android.images

import android.content.ComponentCallbacks2
import android.content.Context
import android.content.res.AssetManager
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.graphics.RectF
import android.os.Build
import android.os.SystemClock
import android.util.LruCache
import android.util.Size
import exact.android.FIT_COVER
import exact.android.FIT_NONE
import exact.android.HTTP_FAIL_CATEGORY_CANCELLED
import exact.android.HTTP_PRIORITY_HIGH
import exact.android.HTTP_PRIORITY_LOW
import exact.android.HTTP_PRIORITY_NORMAL
import exact.android.HttpCallHandle
import exact.android.HttpTransport
import exact.android.IMAGE_BODY_CEILING_BYTES
import exact.android.IMAGE_EVENTS
import java.nio.ByteBuffer
import java.util.concurrent.CancellationException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.PriorityBlockingQueue
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import kotlin.math.ceil

internal const val BITMAP_IMAGES = true

data class ImageCacheKey(
    val url: String,
    val bucketW: Int,
    val bucketH: Int,
    val fit: Int,
)

data class ImageDemandSpec(
    val url: String,
    val widthPx: Int,
    val heightPx: Int,
    val fit: Int,
    val priority: Int,
) : ImageTarget()

internal fun ImageDemandSpec.key() = cacheKey(url, widthPx, heightPx, fit)

private fun cacheKey(url: String, reqWidthPx: Int, reqHeightPx: Int, fit: Int): ImageCacheKey {
    if (fit == FIT_NONE) {
        return ImageCacheKey(url, 0, 0, fit)
    }
    val bw = (((reqWidthPx.coerceIn(32, 2048) + 31) / 32) * 32)
    val bh = (((reqHeightPx.coerceIn(32, 2048) + 31) / 32) * 32)
    return ImageCacheKey(url, bw, bh, fit)
}

// The painted host rounds PNG requests to 128 pixels on the long side.
// Keep small thumbnails cheap and preserve the existing low-RAM threshold.
internal fun preferredPngTarget(
    nw: Int, nh: Int, tw: Int, th: Int, maxBytes: Int, fit: Int,
): Pair<Int, Int>? {
    val longest = maxOf(nw, nh).toLong()
    val wanted = maxOf(tw, th)
    val side = minOf(longest, (wanted + 127L) / 128L * 128L)
    if (side <= wanted) return null
    fun axis(length: Int) = ((length * side + longest - 1L) / longest).toInt()
    val w = axis(nw)
    val h = axis(nh)
    val pixels = w.toLong() * h
    val old = tw.toLong() * th
    if (pixels > maxBytes / 4L) return null
    // A center crop discards much of the decoded image. For covers up to 128 KiB
    // allow a quarter more linear detail, without inflating tiny icons or strips.
    val cover = fit == FIT_COVER && minOf(tw, th) >= 64 &&
        pixels <= 32 * 1024 && side * 4 <= wanted * 5L
    if (!cover && pixels - old > old / 8L) return null
    return w to h
}

internal fun canAverageCover(nw: Int, nh: Int, w: Int, h: Int, maxBytes: Int): Boolean {
    // Cropping a portrait can require more than 256 pixels on the long side.
    // Cap the output area and the temporary source held by each decode worker.
    return w in 64..512 && h in 64..512 && w * h <= 256 * 256 &&
        nw >= 2 * w && nh >= 2 * h &&
        nw.toLong() * nh <= minOf(512 * 1024, maxBytes / 32)
}

internal fun averagePng(
    nw: Int, nh: Int, w: Int, h: Int, read: (Int, IntArray) -> Unit,
): IntArray {
    val row = IntArray(nw)
    val out = IntArray(w * h)
    val sums = LongArray(4 * w)
    val area = nw.toLong() * nh
    var loaded = -1
    for (y in 0 until h) {
        sums.fill(0L)
        // In a common integer grid each source texel spans w by h units,
        // and each output pixel spans nw by nh. Edge texels can straddle both rows.
        val top = y * nh
        val bottom = top + nh
        for (sy in top / h..(bottom - 1) / h) {
            if (sy != loaded) {
                read(sy, row)
                loaded = sy
            }
            val dy = minOf(bottom, (sy + 1) * h) - maxOf(top, sy * h)
            for (x in 0 until w) {
                val left = x * nw
                val right = left + nw
                val i = x * 4
                for (sx in left / w..(right - 1) / w) {
                    val dx = minOf(right, (sx + 1) * w) - maxOf(left, sx * w)
                    val pixel = row[sx]
                    val weight = (pixel ushr 24).toLong() * dx * dy
                    sums[i] += weight
                    sums[i + 1] += ((pixel ushr 16) and 255) * weight
                    sums[i + 2] += ((pixel ushr 8) and 255) * weight
                    sums[i + 3] += (pixel and 255) * weight
                }
            }
        }
        // Bitmap.getPixels and createBitmap exchange unpremultiplied sRGB.
        for (x in 0 until w) {
            val i = x * 4
            val mass = sums[i]
            val alpha = ((mass + area / 2) / area).toInt()
            if (alpha == 0) continue
            fun channel(offset: Int) = ((sums[i + offset] + mass / 2) / mass).toInt()
            out[y * w + x] = (alpha shl 24) or (channel(1) shl 16) or (channel(2) shl 8) or channel(3)
        }
    }
    return out
}

/**
 * Prioritized, decoupled Android image pipeline with size-bucketed RAM LRU, `onTrimMemory`
 * eviction, scene-commit prefetch, per-URL cancellation, persistent `ImageDiskCache`, and
 * software `ImageDecoder` with low-RAM photo decoding (`LLP 1240.003` D3).
 */
class ImageStore(
    context: Context,
    private val assets: AssetManager,
    private val transport: HttpTransport,
    private val address: (String) -> String,
    private val onBatchReady: () -> Unit,
) : ImageEventHost() {
    private val maxRamBytes = (Runtime.getRuntime().maxMemory() / 8L)
        .coerceIn(12L * 1024L * 1024L, 32L * 1024L * 1024L)
        .toInt()
    private class Decoded(val bitmap: Bitmap, val natural: Size)

    private val cache = object : LruCache<ImageCacheKey, Decoded>(maxRamBytes) {
        override fun sizeOf(key: ImageCacheKey, value: Decoded): Int = value.bitmap.allocationByteCount
    }
    private val diskCache = ImageDiskCache(context.cacheDir)
    private val appImages = AppImages<ImageCacheKey, Decoded>(
        AppFiles.forApp(context.filesDir, context.cacheDir),
    ) { it.url }
    private val deliveredInSession = ConcurrentHashMap.newKeySet<String>()
    private val failures = FailureHistory()
    private val pendingUrls = ConcurrentLinkedQueue<String>()
    private val notifyScheduled = AtomicBoolean(false)
    private val seqGen = AtomicLong(0L)
    private val shutdown = AtomicBoolean(false)
    private val poolLock = Any()

    internal class Flight(
        val url: String,
        val demands: LinkedHashMap<ImageCacheKey, Int> = LinkedHashMap(),
        @Volatile var handle: HttpCallHandle? = null,
        @Volatile var cancelled: Boolean = false,
        var completed: Boolean = false,
    ) {
        // A previous flight may have populated the cache or backoff after our first
        // lookup. Recheck before opening this flight to any other demand.
        fun reserve(flights: ConcurrentHashMap<String, Flight>, needed: () -> Boolean): Boolean = synchronized(this) {
            if (flights.putIfAbsent(url, this) != null) return false
            if (needed()) return true
            cancelled = true
            flights.remove(url, this)
            false
        }

        /** Attach a demand if this flight is still open; returns false once cancelled or completed. */
        fun addDemand(key: ImageCacheKey, priority: Int): Boolean = synchronized(this) {
            if (cancelled || completed) return false
            val prev = demands[key]
            demands[key] = if (prev != null) maxOf(prev, priority) else priority
            true
        }

        fun awaiting(key: ImageCacheKey): Boolean = synchronized(this) {
            !cancelled && !completed && key in demands
        }

        /** Claim the next pending demand not yet in [processed], or mark the flight completed when drained. */
        inline fun nextUnprocessedOrComplete(
            processed: Set<ImageCacheKey>,
            onComplete: () -> Unit = {},
        ): ImageCacheKey? = synchronized(this) {
            if (cancelled || completed) {
                completed = true
                return null
            }
            for (k in demands.keys) {
                if (!processed.contains(k)) return k
            }
            completed = true
            onComplete()
            null
        }

        /** Install network handle atomically; cancels it immediately if flight was already cancelled. */
        fun installHandle(newHandle: HttpCallHandle): Boolean {
            val cancelNow = synchronized(this) {
                if (cancelled || completed) {
                    true
                } else {
                    handle = newHandle
                    false
                }
            }
            if (cancelNow) {
                try {
                    newHandle.cancel()
                } catch (_: Throwable) {
                }
                return false
            }
            return true
        }

        /** Cancel flight and return any installed handle to cancel outside the lock. */
        fun cancel(): HttpCallHandle? = synchronized(this) {
            cancelled = true
            val h = handle
            handle = null
            h
        }
    }

    private val flights = ConcurrentHashMap<String, Flight>()
    private val revalidations = ConcurrentHashMap<Long, HttpCallHandle>()

    private fun isCurrent(flight: Flight) =
        !flight.cancelled && !shutdown.get() && flights[flight.url] === flight

    internal fun stillFailed(key: ImageCacheKey): Boolean =
        cache.get(key) == null && appImages[key] == null && flights[key.url]?.awaiting(key) != true

    private class DecodeTask(
        val priority: Int,
        val seq: Long,
        val block: () -> Unit,
    ) : Runnable, Comparable<DecodeTask> {
        override fun run() = block()
        override fun compareTo(other: DecodeTask): Int {
            val p = other.priority.compareTo(priority)
            return if (p != 0) p else other.seq.compareTo(seq) // LIFO within equal priority
        }
    }

    private val decodeWorkers = (Runtime.getRuntime().availableProcessors() / 2).coerceIn(2, 4)
    private val decodePool = ThreadPoolExecutor(
        decodeWorkers,
        decodeWorkers,
        30L,
        TimeUnit.SECONDS,
        PriorityBlockingQueue(),
    ) { r ->
        Thread(r, "ExactImageDecode").apply { isDaemon = true }
    }.apply {
        allowCoreThreadTimeOut(true)
    }
    private val lookupPool = ThreadPoolExecutor(
        4,
        4,
        15L,
        TimeUnit.SECONDS,
        PriorityBlockingQueue(),
    ) { r ->
        Thread(r, "ExactImgLookup").apply { isDaemon = true }
    }.apply {
        allowCoreThreadTimeOut(true)
    }

    private val acceptHeader: String = if (Build.VERSION.SDK_INT >= 31) {
        "image/avif,image/webp,image/png,image/jpeg,*/*;q=0.8"
    } else {
        "image/webp,image/png,image/jpeg,*/*;q=0.8"
    }

    private fun notifyBatch() {
        if (!shutdown.get() && notifyScheduled.compareAndSet(false, true)) onBatchReady()
    }

    fun drainReadyUrls(out: MutableList<String>) {
        notifyScheduled.set(false)
        while (true) {
            val url = pendingUrls.poll() ?: break
            out.add(url)
        }
        if (IMAGE_EVENTS && !shutdown.get()) flushTargets()
    }

    fun onTrimMemory(level: Int) {
        when {
            level >= ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN ||
                level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_CRITICAL -> cache.evictAll()
            level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW -> cache.trimToSize(maxRamBytes / 2)
        }
    }

    /** Trigger prefetch/fetches directly from committed scene delta nodes and cancel retired URLs. */
    fun syncSceneNodes(liveSpecs: List<ImageDemandSpec>) {
        if (shutdown.get()) return
        if (IMAGE_EVENTS && syncTargets(liveSpecs)) notifyBatch()
        // Invalidate a previous app-file miss before requesting this mount's decode.
        retainImages(liveSpecs.mapTo(HashSet(liveSpecs.size)) { it.url })
        for (spec in liveSpecs) {
            if (spec.url.isEmpty()) continue
            if (spec.url.startsWith("exact-vec:")) {
                if (IMAGE_EVENTS && reportCached(spec, true)) notifyBatch()
                continue
            }
            requestIfNeeded(spec.key(), spec.priority, spec)
        }
    }

    private fun retainImages(liveUrls: Set<String>) {
        for ((url, flight) in flights) {
            if (url !in liveUrls && flights.remove(url, flight)) {
                flight.cancel()?.cancel()
            }
        }
        appImages.sync(liveUrls)
    }

    /** Non-blocking draw-time lookup (falls back to triggering a load only on dynamic size changes). */
    fun getOrFetch(url: String, reqWidthPx: Int, reqHeightPx: Int, fit: Int = 0): Bitmap? =
        getOrFetch(url, reqWidthPx, reqHeightPx, fit, null)

    // Keep the header dimensions with each decode. The same URL may yield
    // different source dimensions after a revalidation or eviction.
    internal fun getOrFetch(
        url: String, reqWidthPx: Int, reqHeightPx: Int, fit: Int, natural: RectF?,
    ): Bitmap? {
        val key = cacheKey(url, reqWidthPx, reqHeightPx, fit)
        (if (url.startsWith("app:/")) appImages[key] else cache.get(key))?.let {
            natural?.set(0f, 0f, it.natural.width.toFloat(), it.natural.height.toFloat())
            return it.bitmap
        }
        if (!shutdown.get()) {
            requestIfNeeded(key, HTTP_PRIORITY_HIGH)
        }
        return null
    }

    private fun requestIfNeeded(key: ImageCacheKey, priority: Int, target: ImageDemandSpec? = null) {
        val url = key.url
        val isHttp = url.startsWith("http://") || url.startsWith("https://")
        val appFile = url.startsWith("app:/")
        val assetPath = if (isHttp || appFile) null else bundledAssetPath(url)
        var candidate: Flight
        while (true) {
            if (shutdown.get()) return
            if (if (appFile) !appImages.wanted(key) else cache.get(key) != null) {
                if (IMAGE_EVENTS && reportCached(target, !appFile || appImages[key] != null)) notifyBatch()
                return
            }
            if (!appFile && ((!isHttp && assetPath == null) || failures.suppressed(key, SystemClock.uptimeMillis()))) {
                if (IMAGE_EVENTS && reportCached(target, false)) notifyBatch()
                return
            }
            val existing = flights[url]
            if (existing != null) {
                if (existing.addDemand(key, priority)) return
                flights.remove(url, existing)
                continue
            }
            candidate = Flight(url)
            candidate.addDemand(key, priority)
            val reserved = candidate.reserve(flights) {
                !shutdown.get() && if (appFile) appImages.wanted(key) else {
                    cache.get(key) == null && !failures.suppressed(key, SystemClock.uptimeMillis())
                }
            }
            if (reserved) break
        }
        val flight = candidate
        if (appFile || assetPath != null) {
            if (!enqueueDecode(priority) {
                    try {
                        if (appFile) {
                            loadAppImages(flight)
                        } else if (!flight.cancelled && !shutdown.get()) {
                            decodeAndDeliverAll(flight, null, assetPath, null, null)
                        }
                    } finally {
                        flight.cancel()
                        flights.remove(url, flight)
                    }
                }
            ) {
                flight.cancel()
                flights.remove(url, flight)
            }
            return
        }

        // Check persistent encoded disk cache on a dedicated lookup pool so CPU image decodes
        // never head-of-line block dispatching network fetches for cache misses!
        if (!enqueueLookup(priority) {
                if (flight.cancelled || shutdown.get()) {
                    flight.cancel()
                    flights.remove(url, flight)
                    return@enqueueLookup
                }
                val diskEntry = diskCache.get(url)
                if (diskEntry != null) {
                    val now = System.currentTimeMillis()
                    val state = diskCache.freshness(diskEntry.meta, now, deliveredInSession.contains(url))
                    when (state) {
                        ImageDiskCache.Freshness.FRESH -> {
                            if (!enqueueDecode(priority) {
                                    try {
                                        if (!flight.cancelled && !shutdown.get()) {
                                            decodeAndDeliverAll(flight, diskEntry.bytes, null, null, null)
                                        }
                                    } finally {
                                        flight.cancel()
                                        flights.remove(url, flight)
                                    }
                                }
                            ) {
                                flight.cancel()
                                flights.remove(url, flight)
                            }
                            return@enqueueLookup
                        }
                        ImageDiskCache.Freshness.STALE_WHILE_REVALIDATE -> {
                            if (!enqueueDecode(priority) {
                                    try {
                                        if (!flight.cancelled && !shutdown.get()) {
                                            decodeAndDeliverAll(flight, diskEntry.bytes, null, null, null)
                                        }
                                    } finally {
                                        flight.cancel()
                                        flights.remove(url, flight)
                                    }
                                }
                            ) {
                                flight.cancel()
                                flights.remove(url, flight)
                            }
                            revalidateBackground(url, diskEntry)
                            return@enqueueLookup
                        }
                        ImageDiskCache.Freshness.REVALIDATE -> {
                            startNetworkFetch(flight, priority, diskEntry)
                            return@enqueueLookup
                        }
                        ImageDiskCache.Freshness.EXPIRED -> {}
                    }
                }
                startNetworkFetch(flight, priority, null)
            }
        ) {
            flight.cancel()
            flights.remove(url, flight)
        }
    }

    private fun startNetworkFetch(flight: Flight, priority: Int, revalidating: ImageDiskCache.CachedEntry?) {
        if (flight.cancelled || shutdown.get()) {
            flight.cancel()
            flights.remove(flight.url, flight)
            return
        }
        val headers = ArrayList<Pair<String, String>>(3)
        headers.add("Accept" to acceptHeader)
        if (revalidating != null) {
            revalidating.meta.etag?.let { headers.add("If-None-Match" to it) }
            revalidating.meta.lastModified?.let { headers.add("If-Modified-Since" to it) }
        }
        val handle = try {
            transport.execute(
                id = 0L,
                method = "GET",
                url = address(flight.url),
                headers = headers,
                body = ByteArray(0),
                maxBytes = IMAGE_BODY_CEILING_BYTES,
                priority = priority,
            ) { reply ->
                if (flight.cancelled || shutdown.get() || reply.failureCategory == HTTP_FAIL_CATEGORY_CANCELLED) {
                    flight.cancel()
                    flights.remove(flight.url, flight)
                    return@execute
                }
                if (reply.status == 304 && revalidating != null) {
                    diskCache.refreshMetadataAsync(flight.url, revalidating, reply.headers)
                    if (!enqueueDecode(priority) {
                            try {
                                if (!flight.cancelled && !shutdown.get()) {
                                    decodeAndDeliverAll(flight, revalidating.bytes, null, null, null)
                                }
                            } finally {
                                flight.cancel()
                                flights.remove(flight.url, flight)
                            }
                        }
                    ) {
                        flight.cancel()
                        flights.remove(flight.url, flight)
                    }
                    return@execute
                }
                val bytes = reply.body
                if (!reply.ok || bytes == null || bytes.isEmpty() || reply.status !in 200..299) {
                    fail(flight, reply.status)
                    return@execute
                }
                if (!enqueueDecode(priority) {
                        try {
                            if (!flight.cancelled && !shutdown.get()) {
                                decodeAndDeliverAll(flight, bytes, null, reply.headers, flight.url)
                            }
                        } finally {
                            flight.cancel()
                            flights.remove(flight.url, flight)
                        }
                    }
                ) {
                    flight.cancel()
                    flights.remove(flight.url, flight)
                }
            }
        } catch (error: Throwable) {
            if (error is Exception && error !is CancellationException) {
                fail(flight, 0)
            } else {
                flight.cancel()
                flights.remove(flight.url, flight)
                if (error !is CancellationException) throw error
            }
            return
        }
        if (!flight.installHandle(handle)) {
            flights.remove(flight.url, flight)
        }
    }

    private fun revalidateBackground(url: String, existing: ImageDiskCache.CachedEntry) {
        if (shutdown.get()) return
        val headers = ArrayList<Pair<String, String>>(3)
        headers.add("Accept" to acceptHeader)
        existing.meta.etag?.let { headers.add("If-None-Match" to it) }
        existing.meta.lastModified?.let { headers.add("If-Modified-Since" to it) }
        val revalId = seqGen.incrementAndGet()
        val done = AtomicBoolean(false)
        val handle = try {
            transport.execute(
                id = 0L,
                method = "GET",
                url = address(url),
                headers = headers,
                body = ByteArray(0),
                maxBytes = IMAGE_BODY_CEILING_BYTES,
                priority = HTTP_PRIORITY_LOW,
            ) { reply ->
                done.set(true)
                revalidations.remove(revalId)
                if (shutdown.get()) return@execute
                if (reply.status == 304) {
                    diskCache.refreshMetadataAsync(url, existing, reply.headers)
                } else if (reply.ok && reply.status in 200..299 && reply.body != null && reply.body.isNotEmpty()) {
                    enqueueDecode(HTTP_PRIORITY_LOW) {
                        if (shutdown.get()) return@enqueueDecode
                        val probe = decodeBitmap(reply.body, null, 64, 64, 0)
                        if (probe != null && !shutdown.get()) {
                            diskCache.storeAsync(url, reply.headers, reply.body)
                        }
                    }
                }
            }
        } catch (_: Throwable) {
            return
        }
        if (shutdown.get()) {
            try {
                handle.cancel()
            } catch (_: Throwable) {
            }
            return
        }
        if (!done.get()) {
            revalidations[revalId] = handle
            if (shutdown.get() || done.get()) {
                revalidations.remove(revalId, handle)
                if (shutdown.get()) {
                    try {
                        handle.cancel()
                    } catch (_: Throwable) {
                    }
                }
            }
        }
    }

    /** Reads an app file afresh for each demanded size. */
    private fun loadAppImages(flight: Flight) {
        val processed = HashSet<ImageCacheKey>(4)
        var missed: HashSet<ImageCacheKey>? = null
        while (true) {
            val key = flight.nextUnprocessedOrComplete(processed) {
                if (!isCurrent(flight)) return
                if (IMAGE_EVENTS) reportOutcomes(processed, missed)
            } ?: break
            processed.add(key)
            if (flight.cancelled || shutdown.get()) return
            val loaded = appImages.load(key, IMAGE_BODY_CEILING_BYTES, { isCurrent(flight) }) { bytes ->
                decodeBitmap(bytes, null, key.bucketW, key.bucketH, key.fit)?.also { it.bitmap.prepareToDraw() }
            }
            if (!loaded) {
                if (missed == null) missed = HashSet()
                missed.add(key)
            }
        }
        if (flight.cancelled || shutdown.get()) return
        val loaded = processed.size > (missed?.size ?: 0)
        if (loaded) pendingUrls.add(flight.url)
        if (loaded || IMAGE_EVENTS && missed != null) notifyBatch()
    }

    private fun decodeAndDeliverAll(
        flight: Flight,
        bytes: ByteArray?,
        assetPath: String?,
        storeHeaders: List<Pair<String, String>>?,
        storeUrl: String?,
    ) {
        val processed = HashSet<ImageCacheKey>(4)
        var missed: HashSet<ImageCacheKey>? = null
        var anyDecoded = false
        while (true) {
            val key = flight.nextUnprocessedOrComplete(processed) {
                // Publish before a replacement can attach or start its own flight for this URL.
                if (!isCurrent(flight)) return
                failures.decoded(flight.url, processed, missed, assetPath != null, SystemClock.uptimeMillis())
                if (IMAGE_EVENTS) reportOutcomes(processed, missed)
            } ?: break
            processed.add(key)
            if (flight.cancelled || shutdown.get()) return
            if (cache.get(key) != null) {
                anyDecoded = true
                continue
            }
            val decoded = decodeBitmap(bytes, assetPath, key.bucketW, key.bucketH, key.fit)
            if (decoded != null) {
                decoded.bitmap.prepareToDraw()
                synchronized(flight) {
                    if (!isCurrent(flight)) return
                    cache.put(key, decoded)
                }
                anyDecoded = true
            } else {
                if (missed == null) missed = HashSet()
                missed.add(key)
            }
        }
        if (flight.cancelled || shutdown.get()) return
        if (anyDecoded) {
            if (deliveredInSession.size < 1024) {
                deliveredInSession.add(flight.url)
            }
            if (bytes != null && storeHeaders != null && storeUrl != null) {
                diskCache.storeAsync(storeUrl, storeHeaders, bytes)
            }
            pendingUrls.add(flight.url)
        }
        if (anyDecoded || IMAGE_EVENTS && processed.isNotEmpty()) notifyBatch()
    }

    /** Only the current flight may publish a failure or suppress a later retry. */
    private fun fail(flight: Flight, httpStatus: Int) {
        val url = flight.url
        synchronized(flight) {
            if (!isCurrent(flight)) return
            flight.cancel()
            failures.transport(url, httpStatus, SystemClock.uptimeMillis())
            if (IMAGE_EVENTS) reportOutcomes(flight.demands.keys, flight.demands.keys)
            flights.remove(url, flight)
        }
        if (IMAGE_EVENTS) notifyBatch()
    }

    private fun decodeBitmap(
        bytes: ByteArray?,
        assetPath: String?,
        bucketW: Int,
        bucketH: Int,
        fit: Int,
    ): Decoded? {
        return try {
            val src = if (assetPath != null) {
                ImageDecoder.createSource(assets, assetPath)
            } else if (bytes != null) {
                ImageDecoder.createSource(ByteBuffer.wrap(bytes))
            } else {
                return null
            }
            var natural: Size? = null
            var average: Pair<Int, Int>? = null
            val bitmap = ImageDecoder.decodeBitmap(src) { decoder, info, _ ->
                natural = info.size
                // Software allocator keeps GestureController software-canvas rendering safe (LLP 1240.003 D3).
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                val nw = info.size.width
                val nh = info.size.height
                var pixels = nw.toLong() * nh
                if (fit != FIT_NONE && bucketW > 0 && bucketH > 0 && nw > 0 && nh > 0) {
                    val sx = bucketW.toFloat() / nw.toFloat()
                    val sy = bucketH.toFloat() / nh.toFloat()
                    val scale = minOf(1f, maxOf(sx, sy))
                    if (scale < 1f) {
                        val tw = ceil(nw * scale).toInt().coerceAtLeast(1)
                        val th = ceil(nh * scale).toInt().coerceAtLeast(1)
                        val png = if (info.mimeType == "image/png") {
                            preferredPngTarget(nw, nh, tw, th, maxRamBytes, fit)
                        } else null
                        val width = png?.first ?: tw
                        val height = png?.second ?: th
                        if (fit == FIT_COVER && info.mimeType == "image/png" && !info.isAnimated &&
                            info.colorSpace?.isSrgb == true && canAverageCover(nw, nh, width, height, maxRamBytes)
                        ) {
                            average = width to height
                        } else if (width != nw || height != nh) {
                            decoder.setTargetSize(width, height)
                        }
                        pixels = width.toLong() * height
                    }
                }
                // Low-RAM decoding quantizes even lossless opaque PNGs to RGB565.
                // Preserve their colors when the target fits the byte-budgeted cache.
                if (info.mimeType != "image/png" || pixels > maxRamBytes / 4L) {
                    decoder.memorySizePolicy = ImageDecoder.MEMORY_POLICY_LOW_RAM
                }
            }
            val size = natural ?: return null
            val (w, h) = average ?: return Decoded(bitmap, size)
            try {
                val pixels = averagePng(bitmap.width, bitmap.height, w, h) { y, row ->
                    bitmap.getPixels(row, 0, row.size, 0, y, row.size, 1)
                }
                Decoded(Bitmap.createBitmap(pixels, w, h, Bitmap.Config.ARGB_8888), size)
            } finally {
                bitmap.recycle()
            }
        } catch (_: Exception) {
            null
        } catch (_: OutOfMemoryError) {
            null
        }
    }

    private fun enqueueLookup(priority: Int, block: () -> Unit): Boolean {
        synchronized(poolLock) {
            if (shutdown.get() || lookupPool.isShutdown) return false
            return try {
                lookupPool.execute(DecodeTask(priority, seqGen.incrementAndGet(), block))
                true
            } catch (_: RejectedExecutionException) {
                false
            }
        }
    }

    private fun enqueueDecode(priority: Int, block: () -> Unit): Boolean {
        synchronized(poolLock) {
            if (shutdown.get() || decodePool.isShutdown) return false
            return try {
                decodePool.execute(DecodeTask(priority, seqGen.incrementAndGet(), block))
                true
            } catch (_: RejectedExecutionException) {
                false
            }
        }
    }

    private fun bundledAssetPath(url: String): String? {
        var path = url
        while (path.startsWith("./")) {
            path = path.removePrefix("./")
        }
        val stripped = path.removePrefix("assets/")
        if (stripped == path || stripped.isEmpty() || stripped.startsWith("/") || stripped.contains('\\')) {
            return null
        }
        val parts = stripped.split('/')
        if (parts.any { it.isEmpty() || it == "." || it == ".." || it.startsWith('.') }) return null
        return "app_assets/$stripped"
    }

    /** A transport error applies to the URL. A decoder can fail for just one size or fit. */
    internal class FailureHistory {
        private class Recent<K> : LinkedHashMap<K, HttpFailureBackoff>(16, 0.75f, true) {
            override fun removeEldestEntry(eldest: MutableMap.MutableEntry<K, HttpFailureBackoff>?) = size > 1024
        }
        private val sources = Recent<String>()
        private val bitmaps = Recent<ImageCacheKey>()

        @Synchronized
        fun suppressed(key: ImageCacheKey, now: Long): Boolean =
            sources[key.url]?.let { isHttpRetrySuppressed(it, now) } == true ||
                bitmaps[key]?.let { isHttpRetrySuppressed(it, now) } == true

        @Synchronized
        fun transport(url: String, status: Int, now: Long) {
            sources[url] = nextHttpFailureBackoff(sources[url], status, now)
        }

        @Synchronized
        fun decoded(url: String, keys: Set<ImageCacheKey>, missed: Set<ImageCacheKey>?, asset: Boolean, now: Long) {
            sources.remove(url)
            if (bitmaps.isEmpty() && missed == null) return
            for (key in keys) {
                if (missed == null || key !in missed) {
                    bitmaps.remove(key)
                } else {
                    bitmaps[key] = if (asset) HttpFailureBackoff(1, Long.MAX_VALUE, true)
                    else nextHttpFailureBackoff(bitmaps[key], 422, now)
                }
            }
        }

        @Synchronized
        fun clear() {
            sources.clear()
            bitmaps.clear()
        }
    }

    fun shutdown() {
        synchronized(poolLock) {
            if (!shutdown.compareAndSet(false, true)) return
            lookupPool.shutdownNow()
            decodePool.shutdownNow()
        }
        retainImages(emptySet())
        for ((id, handle) in revalidations.entries.toList()) {
            revalidations.remove(id, handle)
            try {
                handle.cancel()
            } catch (_: Throwable) {
            }
        }
        diskCache.shutdown()
        pendingUrls.clear()
        if (IMAGE_EVENTS) clearTargets()
        cache.evictAll()
        failures.clear()
        deliveredInSession.clear()
    }

    internal data class HttpFailureBackoff(
        val attempts: Int,
        val retryAfterMs: Long,
        val permanent: Boolean,
    )

    /**
     * Pure-JVM helper exercising `Flight` demand-draining and cancellation transitions directly
     * (used by JVM regression tests without requiring Android `ImageDecoder` / `LruCache`).
     */
    internal companion object {
        const val HTTP_RETRY_BASE_MS = 5_000L
        const val HTTP_RETRY_MAX_MS = 60_000L

        /** Permanent 4xx failures stay suppressed while retained. Transient failures back off exponentially. */
        fun nextHttpFailureBackoff(
            prev: HttpFailureBackoff?,
            status: Int,
            nowMs: Long,
        ): HttpFailureBackoff {
            val permanent = status in 400..499 && status != 408 && status != 422 && status != 429
            val attempts = ((prev?.attempts ?: 0) + 1).coerceAtMost(8)
            if (permanent) {
                return HttpFailureBackoff(attempts = attempts, retryAfterMs = Long.MAX_VALUE, permanent = true)
            }
            val delay = (HTTP_RETRY_BASE_MS shl (attempts - 1).coerceAtMost(4)).coerceAtMost(HTTP_RETRY_MAX_MS)
            return HttpFailureBackoff(attempts = attempts, retryAfterMs = nowMs + delay, permanent = false)
        }

        fun isHttpRetrySuppressed(backoff: HttpFailureBackoff, nowMs: Long): Boolean =
            backoff.permanent || nowMs < backoff.retryAfterMs
    }
}
