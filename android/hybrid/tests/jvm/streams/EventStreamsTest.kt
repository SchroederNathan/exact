package exact.android

import android.os.SystemClock
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executor
import java.util.concurrent.Executors
import java.util.concurrent.Future
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/** What the reader uses of the activity. */
internal interface ExactActivity {
    val owner: Executor
    val sessionHandle: Long

    fun nowMs(): Long

    fun drainOwner()
}

private const val OPEN = 0
private const val BYTES = 1
private const val CLOSED = 2
private const val IDLE = 3
private const val FAILED = 4

/** Reads the servers of this process through [EventStreams]. The arguments name each seeded copy and its case. */
object EventStreamsTest {
    private data class Input(val kind: Int, val status: Int, val text: String)

    /** Stands in for the engine and for the threads of the app. */
    private class Host(pkg: String) {
        private val timers = Executors.newScheduledThreadPool(1) { Thread(it).apply { isDaemon = true } }
        private val owner = Executors.newSingleThreadExecutor { Thread(it).apply { isDaemon = true } }
        private val waiting = ConcurrentHashMap<Runnable, Future<*>>()
        private val type = Class.forName("$pkg.EventStreams")
        private val inputs = LinkedBlockingQueue<Input>()

        /** Whether the engine takes each read at once. */
        @Volatile var reads = true

        private val streams: Any = type.constructors.single().newInstance(
            owner,
            { task: Runnable, ms: Long -> waiting.put(task, timers.schedule(task, ms, TimeUnit.MILLISECONDS)); true },
            { task: Runnable -> waiting.remove(task)?.cancel(false); Unit },
            { address: String -> address },
            { id: Long, kind: Int, status: Int, data: ByteArray ->
                inputs.add(Input(kind, status, String(data)))
                if (kind == BYTES && reads) run(command(1, id))
                if (kind >= CLOSED || kind == OPEN && status != 200) run(command(2, id))
            },
        )

        private fun run(commands: ByteArray) {
            type.getMethod("run", ByteArray::class.java).invoke(streams, commands)
        }

        private fun command(kind: Int, id: Long) = frame(kind, id).array()

        private fun frame(kind: Int, id: Long, more: Int = 0) =
            ByteBuffer.allocate(9 + more).order(ByteOrder.LITTLE_ENDIAN).put(kind.toByte()).putLong(id)

        fun start(server: ServerSocket, idle: Int, wait: Int = 0) {
            val request = "http://127.0.0.1:${server.localPort}/feed\u0000Accept\u0000text/event-stream\u0000X-Token\u0000a b"
            val frame = frame(0, 1, 12 + request.length)
            frame.putInt(idle).putInt(wait).putInt(request.length).put(request.toByteArray())
            owner.submit { run(frame.array()) }.get()
        }

        fun take() = owner.submit { run(command(1, 1)) }.get()

        fun stop() = owner.submit { run(command(2, 1)) }.get()

        fun wake() = owner.submit { type.getMethod("wake").invoke(streams) }.get()

        fun next(within: Long = 3_000): Input? = inputs.poll(within, TimeUnit.MILLISECONDS)

        fun expect(kind: Int, status: Int = 0): String {
            val input = next()
            check(input?.kind == kind && input.status == status) { "got $input, not kind $kind with $status" }
            return input!!.text
        }

        fun silent() = next(300).let { check(it == null) { "got $it after the end" } }
    }

    private const val HEAD = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"

    private fun Socket.head(): String {
        val head = StringBuilder()
        while (!head.endsWith("\r\n\r\n")) head.append(getInputStream().read().also { check(it >= 0) }.toChar())
        return head.toString()
    }

    private fun Socket.say(text: String) = getOutputStream().write(text.toByteArray())

    private fun serving(use: (ServerSocket) -> Unit) =
        ServerSocket(0, 5, InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1))).use {
            it.soTimeout = 3_000
            use(it)
        }

    private fun Socket.isLeft() {
        soTimeout = 3_000
        val end = runCatching { getInputStream().read() }
        check(end.getOrDefault(-1) < 0 && end.exceptionOrNull() !is java.net.SocketTimeoutException) { "the socket stayed open" }
    }

    private val cases = mapOf<String, (Host) -> Unit>(
        "the server gets the headers of the request and no wish for gzip" to { host ->
            serving { server ->
                host.start(server, 60_000)
                server.accept().use {
                    val head = it.head()
                    for (line in listOf("GET /feed HTTP/1.1", "Accept: text/event-stream", "X-Token: a b", "Accept-Encoding: identity")) {
                        check("$line\r\n" in head) { "$line is missing: $head" }
                    }
                    it.say(HEAD + "data: 1\n\n")
                    check(host.expect(OPEN, 200) == "text/event-stream")
                    check(host.expect(BYTES) == "data: 1\n\n")
                }
                host.expect(CLOSED)
                host.silent()
            }
        },
        "a redirect ends the stream" to { host ->
            serving { server ->
                host.start(server, 60_000)
                server.accept().use {
                    it.head()
                    it.say("HTTP/1.1 302 Found\r\nLocation: /other\r\nContent-Length: 0\r\n\r\n")
                    host.expect(OPEN, 302)
                }
                host.silent()
            }
        },
        "the engine takes one small part at a time" to { host ->
            host.reads = false
            serving { server ->
                host.start(server, 60_000)
                server.accept().use {
                    it.head()
                    val sent = (0 until 1_000).joinToString(",")
                    it.say(HEAD + sent)
                    host.expect(OPEN, 200)
                    var got = ""
                    while (got.length < sent.length) {
                        val part = host.expect(BYTES)
                        check(part.length <= 1024) { "${part.length} bytes at once" }
                        got += part
                        host.next(50).let { check(it == null) { "a part came before the engine took the last" } }
                        host.take()
                    }
                    check(got == sent)
                }
            }
        },
        "a server that never ends its headers is silent" to { host ->
            serving { server ->
                host.start(server, 600)
                server.accept().use {
                    it.head()
                    it.say("HTTP/1.1 200 OK\r\nX-Slow: ")
                    val deadline = System.nanoTime() + 1_500_000_000
                    while (System.nanoTime() < deadline && runCatching { it.say("a") }.isSuccess) Thread.sleep(100)
                }
                host.expect(IDLE)
                host.silent()
            }
        },
        "each byte renews the time that a server may be silent" to { host ->
            serving { server ->
                host.start(server, 700)
                server.accept().use {
                    it.head()
                    it.say(HEAD)
                    host.expect(OPEN, 200)
                    repeat(4) { _ ->
                        Thread.sleep(300)
                        it.say(":")
                        check(host.expect(BYTES) == ":")
                    }
                    host.expect(IDLE)
                    it.isLeft()
                }
                host.silent()
            }
        },
        "a connection waits before it opens and can be stopped until then" to { host ->
            serving { server ->
                host.start(server, 60_000, 800)
                server.soTimeout = 400
                check(runCatching { server.accept() }.isFailure) { "it opened at once" }
                server.soTimeout = 3_000
                server.accept().use {
                    it.head()
                    it.say("HTTP/1.1 500 Failed\r\nContent-Length: 0\r\n\r\n")
                    host.expect(OPEN, 500)
                }
                host.start(server, 60_000, 400)
                host.stop()
                server.soTimeout = 800
                check(runCatching { server.accept() }.isFailure) { "it opened after its end" }
            }
        },
        "an app that slept opens a connection whose wait has passed" to { host ->
            serving { server ->
                host.start(server, 60_000, 30_000)
                SystemClock.slept += 30_000
                host.wake()
                server.accept().close()
            }
        },
        "an app that slept hears once that the stream was silent" to { host ->
            serving { server ->
                for (lost in listOf(true, false)) {
                    host.start(server, 60_000)
                    server.accept().use {
                        it.head()
                        it.say(HEAD)
                        host.expect(OPEN, 200)
                        SystemClock.slept += 60_000
                        if (lost) it.close() else host.wake()
                        host.expect(IDLE)
                        host.wake()
                        host.silent()
                    }
                }
            }
        },
        "a stopped stream closes its socket and says nothing more" to { host ->
            serving { server ->
                host.start(server, 60_000)
                server.accept().use {
                    it.head()
                    it.say(HEAD)
                    host.expect(OPEN, 200)
                    host.stop()
                    it.isLeft()
                }
                host.silent()
            }
        },
        "a refused connection has a reason" to { host ->
            val gone = ServerSocket(0).also { it.close() }
            host.start(gone, 60_000)
            check(host.expect(FAILED).isNotEmpty())
            host.silent()
        },
    )

    @JvmStatic
    fun main(args: Array<String>) {
        for ((name, case) in cases) {
            runCatching { case(Host("exact.android.real")) }.onFailure { throw AssertionError(name, it) }
        }
        val seeds = args.toList().chunked(2)
        for ((pkg, name) in seeds) {
            check(runCatching { cases.getValue(name)(Host("exact.android.$pkg")) }.isFailure) { "$pkg passed: $name" }
        }
        println("EventStreamsTest passed; refused ${seeds.size} seeds")
    }
}
