package exact.android

import android.content.Context
import android.media.MediaPlayer
import android.net.ConnectivityManager
import android.net.TrafficStats
import android.os.Handler
import android.os.Looper
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.ServerSocket
import java.net.URI
import java.util.UUID
import kotlin.concurrent.thread

internal const val VIDEO_START = true

internal class VideoBindings<T>(capacity: Int) : HashMap<Int, T>(capacity) {
    val rates = RecentRates()
}

internal fun startPlayer(bindings: VideoBindings<*>): MediaPlayer = StartPlayer(bindings.rates)

internal class RecentRates {
    private val samples = ArrayDeque<Pair<Long, Double>>(4)

    @Synchronized fun record(bytes: Long, elapsed: Long, now: Long = System.nanoTime()) {
        if (bytes < 32768 || elapsed <= 0) return
        if (samples.size == 4) samples.removeFirst()
        samples.addLast(now to bytes * 8e9 / elapsed)
    }

    @Synchronized fun budget(now: Long = System.nanoTime()): Double? =
        samples.filter { now - it.first < 30_000_000_000L }.maxOfOrNull { it.second }?.times(0.85)
}

internal fun MediaPlayer.preparedStart() {
    (this as? StartPlayer)?.finishSample()
}

internal fun MediaPlayer.changedBox(width: Int, height: Int, fit: Int): Boolean =
    (this as? StartPlayer)?.bounds?.changed(width, height, fit) == true

private fun received() = try {
    TrafficStats.getUidRxBytes(android.os.Process.myUid())
} catch (_: SecurityException) {
    -1L
}

internal class StartPlayer(val rates: RecentRates = RecentRates()) : MediaPlayer() {
    @Volatile var bounds: VideoBounds? = null
    var finishSample: () -> Unit = {}
    private var cancel: (() -> Unit)? = null
    private var retired = false

    @Synchronized fun track(close: (() -> Unit)?): Boolean {
        if (retired) return false
        cancel = close
        return true
    }

    override fun release() {
        val close = synchronized(this) {
            retired = true
            cancel.also { cancel = null }
        }
        try {
            close?.invoke()
        } finally {
            super.release()
        }
    }
}

/** Android starts at the bandwidth listed first, then measures the connection itself. */
internal fun MediaPlayer.startVideo(
    context: Context, url: String, width: Int, height: Int, fit: Int, ready: (String) -> Unit,
) {
    val source = android.net.Uri.parse(url).normalizeScheme().toString()
    val uri = runCatching { URI(source) }.getOrNull()
    if (uri == null || uri.scheme !in listOf("https", "http") || uri.host == null ||
        uri.userInfo != null || !uri.path.endsWith(".m3u8", true) || width <= 0 || height <= 0
    ) return ready(source)

    val player = this as StartPlayer
    val main = Handler(Looper.getMainLooper())
    thread(name = "HLS start") {
        val master = try {
            val network = context.getSystemService(ConnectivityManager::class.java)
            player.firstVariant(uri, width, height, fit) { network == null || network.isActiveNetworkMetered }
        } catch (_: Exception) {
            null
        }
        if (master == null) main.post { ready(source) }
        else player.serveMaster(master, source) { url ->
            // Android reports bytes by app. Sample only the initial buffer, off the UI thread.
            val before = received()
            val start = System.nanoTime()
            main.post {
                if (before >= 0 && url != source) player.finishSample = {
                    thread(name = "HLS rate") {
                        val bytes = received() - before
                        player.rates.record(bytes, System.nanoTime() - start)
                    }
                }
                ready(url)
            }
        }
    }
}

internal class VideoResolution(val w: Int, val h: Int) {
    val pixels = w.toLong() * h
    fun fits(width: Int, height: Int, fit: Int) =
        if (fit == 3) w <= width || h <= height else w <= width && h <= height
}

/** Keep just the dimensions after handing the master to MediaPlayer. */
internal class VideoBounds(private val sizes: List<VideoResolution>, width: Int, height: Int, fit: Int) {
    private val fallback = 1 shl sizes.indices.minBy { sizes[it].pixels }
    private val selected = mask(width, height, fit)

    private fun mask(width: Int, height: Int, fit: Int): Int {
        var bits = 0
        for (i in sizes.indices) {
            if (sizes[i].fits(width, height, fit)) bits = bits or (1 shl i)
        }
        return if (bits == 0) fallback else bits
    }

    fun allows(index: Int) = selected and (1 shl index) != 0
    fun changed(width: Int, height: Int, fit: Int) =
        width > 0 && height > 0 && mask(width, height, fit) != selected
}

private class Variant(val size: VideoResolution, val rate: Long, val lines: String)

internal fun StartPlayer.firstVariant(uri: URI, width: Int, height: Int, fit: Int, metered: () -> Boolean): String? {
    if (metered()) return null
    val deadline = System.nanoTime() + 2_000_000_000L
    val request = uri.toURL().openConnection() as HttpURLConnection
    val text = try {
        request.connectTimeout = 2000
        request.readTimeout = 2000
        request.instanceFollowRedirects = false
        if (!track(request::disconnect)) return null
        if (request.responseCode != 200) return null
        request.inputStream.use { input ->
            val bytes = ByteArray(128 * 1024 + 1)
            var size = 0
            while (size < bytes.size) {
                if (System.nanoTime() > deadline) return null
                val count = input.read(bytes, size, bytes.size - size)
                if (count < 0) break
                size += count
            }
            if (size == bytes.size) return null
            String(bytes, 0, size, Charsets.UTF_8)
        }
    } finally {
        track(null)
        request.disconnect()
    }
    if (metered()) return null
    return orderMaster(uri, text, width, height, fit)
}

private fun URI.effectivePort() = if (port >= 0) port else if (scheme.equals("https", true)) 443 else 80

/** A comma inside a quoted value such as CODECS does not start an attribute. */
private fun streamAttributes(tag: String): Map<String, String>? {
    val fields = HashMap<String, String>()
    var start = tag.indexOf(':') + 1
    var quoted = false
    for (i in start..tag.length) {
        when (tag.getOrNull(i)) {
            '"' -> quoted = !quoted
            ',', null -> if (!quoted) {
                val field = tag.substring(start, i).trim()
                fields[field.substringBefore('=')] = field.substringAfter('=')
                start = i + 1
            }
        }
    }
    return fields.takeUnless { quoted }
}

internal fun StartPlayer.orderMaster(uri: URI, text: String, width: Int, height: Int, fit: Int): String? {
    val lines = text.lineSequence().filter { it.isNotBlank() }.iterator()
    if (!lines.hasNext() || lines.next() != "#EXTM3U") return null
    val header = StringBuilder("#EXTM3U\n")
    val variants = mutableListOf<Variant>()
    while (lines.hasNext()) {
        val tag = lines.next()
        if (tag.startsWith("#EXT-X-VERSION:") || tag == "#EXT-X-INDEPENDENT-SEGMENTS") {
            header.appendLine(tag)
            continue
        }
        if (!tag.startsWith("#EXT-X-STREAM-INF:") || variants.size == 8 || !lines.hasNext()) return null
        val fields = streamAttributes(tag) ?: return null
        val size = fields["RESOLUTION"] ?: return null
        val w = size.substringBefore('x').toIntOrNull() ?: return null
        val h = size.substringAfter('x', "").toIntOrNull() ?: return null
        val path = lines.next()
        if (w <= 0 || h <= 0 || path.startsWith('#')) return null
        val url = uri.resolve(path)
        if (url.userInfo != null || !url.scheme.equals(uri.scheme, true) ||
            !url.host.equals(uri.host, true) || url.effectivePort() != uri.effectivePort()
        ) return null
        fun rate(name: String) = fields[name]?.toLongOrNull()?.takeIf { it > 0 }
        val cost = rate("AVERAGE-BANDWIDTH") ?: rate("BANDWIDTH") ?: return null
        val link = url.toString().replaceBefore(':', uri.scheme)
        variants.add(Variant(VideoResolution(w, h), cost, "$tag\n$link\n"))
    }
    if (variants.isEmpty()) return null
    val limit = VideoBounds(variants.map { it.size }, width, height, fit)
    bounds = limit
    val allowed = variants.filterIndexed { i, _ -> limit.allows(i) }
    val budget = rates.budget()
    val best = allowed.filter { budget == null || it.rate <= budget }.maxByOrNull { it.size.pixels }
        ?: allowed.minBy { it.rate }
    header.append(best.lines)
    for (variant in allowed) if (variant !== best) header.append(variant.lines)
    return header.toString()
}

/** MediaPlayer needs an HTTP URL for HLS. Only the master passes through this one-use socket. */
internal fun StartPlayer.serveMaster(master: String, original: String, ready: (String) -> Unit) {
    val server = try {
        ServerSocket(0, 1, InetAddress.getByName("127.0.0.1"))
    } catch (_: Exception) {
        return ready(original)
    }
    server.use {
        val path = "/${UUID.randomUUID()}.m3u8"
        try {
            val bytes = master.toByteArray()
            val deadline = System.nanoTime() + 5_000_000_000L
            if (!track(server::close)) return
            ready("http://127.0.0.1:${server.localPort}$path")
            while (true) {
                val left = deadline - System.nanoTime()
                if (left <= 0) return
                server.soTimeout = (left / 1_000_000).toInt().coerceAtLeast(1)
                server.accept().use { client ->
                    if (!track(client::close)) return
                    if (!client.probe(path, bytes)) return
                }
                if (!track(server::close)) return
            }
        } catch (_: java.io.IOException) {
            // Releasing the player closes the socket even while accept or read is blocked.
        } finally {
            track(null)
        }
    }
}

/** Only a HEAD probe leaves the master available for a subsequent GET. */
private fun java.net.Socket.probe(path: String, bytes: ByteArray): Boolean {
    soTimeout = 1000
    val input = getInputStream().buffered()
    val deadline = System.nanoTime() + 1_000_000_000L
    val request = StringBuilder()
    while (!request.endsWith("\r\n\r\n")) {
        if (request.length >= 8192 || System.nanoTime() > deadline) return false
        val byte = input.read()
        if (byte < 0) return false
        request.append(byte.toChar())
    }
    val head = request.startsWith("HEAD $path HTTP/")
    if (!head && !request.startsWith("GET $path HTTP/")) return false
    val headers = "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\n" +
        "Content-Length: ${bytes.size}\r\nConnection: close\r\n\r\n"
    getOutputStream().apply {
        write(headers.toByteArray())
        if (!head) write(bytes)
    }
    return head
}
