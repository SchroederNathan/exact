package exact.android

import android.content.Context
import android.content.ContextWrapper
import android.os.Looper
import java.io.BufferedInputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread

/** Answers `/warm`. It hangs up when it has taken the first request for any other path. */
private class Server {
    private val socket = ServerSocket(0, 16, InetAddress.getByName("127.0.0.1"))
    val port get() = socket.localPort
    val taken = AtomicInteger()

    init {
        thread(isDaemon = true) {
            while (true) {
                val connection = socket.accept()
                thread(isDaemon = true) { connection.use { serve(BufferedInputStream(it.getInputStream()), it::getOutputStream) } }
            }
        }
    }

    private fun serve(input: BufferedInputStream, output: () -> java.io.OutputStream) {
        fun until(end: String): String? {
            val text = StringBuilder()
            while (!text.endsWith(end)) text.append(input.read().also { if (it < 0) return null }.toChar())
            return text.toString()
        }
        while (true) {
            val head = until("\r\n\r\n") ?: return
            val length = Regex("content-length: *(\\d+)", RegexOption.IGNORE_CASE).find(head)
            // Only an empty body comes in chunks here.
            if (length == null && head.contains("chunked", ignoreCase = true)) until("0\r\n\r\n")
            input.readNBytes(length?.groupValues?.get(1)?.toInt() ?: 0)
            if (" /warm " !in head && taken.incrementAndGet() == 1) return
            output().write("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".toByteArray())
        }
    }
}

/** Sends [method] over a connection that has already served a request. Says what went wrong, or null. */
private fun fault(backend: HttpBackend, method: String, body: String, writes: Boolean): String? {
    val server = Server()
    fun send(method: String, path: String, body: String, writes: Boolean): HttpReply {
        val reply = CompletableFuture<HttpReply>()
        val url = "http://127.0.0.1:${server.port}$path"
        backend.executeWithin(0, method, url, emptyList(), body.toByteArray(), writes, 1024, HTTP_PRIORITY_HIGH, { false }) {
            reply.complete(it)
        }
        return reply.get(20, TimeUnit.SECONDS)
    }
    check(send("GET", "/warm", "", false).status == 200)
    val reply = send(method, "/order", body, writes)
    val seen = server.taken.get() to reply.status
    // A read arrives again and gets its answer.
    return if (seen == if (writes) 1 to 0 else 2 to 200) null else "the server took it ${seen.first}x, status ${seen.second}"
}

fun main() {
    @Suppress("DEPRECATION")
    Looper.prepareMainLooper()
    val activityThread = Class.forName("android.app.ActivityThread")
    val main = activityThread.getMethod("systemMain").invoke(null)
    val system = activityThread.getMethod("getSystemContext").invoke(main) as Context
    val context = object : ContextWrapper(system) {
        override fun getApplicationContext(): Context = this
    }
    val writes = listOf("POST" to "a ticket", "POST" to "", "PUT" to "a ticket", "PATCH" to "", "DELETE" to "")
    var faults = 0
    for (backend in listOf(PlatformHttpEngineBackend(context), PooledUrlConnectionBackend())) {
        val cases = writes.map { Triple(it.first, it.second, true) } + Triple("GET", "", false)
        // `HttpURLConnection` repeats no body, so there a read that is a POST fails too.
        val reads = if (backend is PlatformHttpEngineBackend) listOf(Triple("POST", "a query", false)) else emptyList()
        for ((method, body, write) in cases + reads) {
            val fault = fault(backend, method, body, write) ?: continue
            faults++
            println("${backend.javaClass.simpleName} ${if (write) "write" else "read"} $method ${body.length} bytes: $fault")
        }
    }
    println(if (faults == 0) "each write was sent once" else "$faults faults")
    System.exit(0)
}
