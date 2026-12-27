package exact.android

import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import java.io.IOException
import java.net.HttpURLConnection
import java.net.SocketTimeoutException
import java.net.URL
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.Executor
import java.util.concurrent.Semaphore
import kotlin.concurrent.thread

internal const val EVENT_STREAMS = true
internal typealias StreamSlot = EventStreams

internal object StreamNative {
    /** The commands of `Session::take_streams`, or null when there are none. */
    @JvmStatic external fun take(handle: Long, nowMs: Long): ByteArray?

    @JvmStatic external fun input(handle: Long, id: Long, kind: Int, status: Int, data: ByteArray, nowMs: Long)
}

internal fun eventStreams(host: ExactActivity, address: (String) -> String): EventStreams {
    val timers = Handler(Looper.getMainLooper())
    return EventStreams(host.owner, timers::postDelayed, timers::removeCallbacks, address) { id, kind, status, data ->
        val session = host.sessionHandle
        if (session != 0L) {
            StreamNative.input(session, id, kind, status, data, host.nowMs())
            host.drainOwner()
        }
    }
}

internal fun EventStreams.drain(handle: Long, nowMs: Long) {
    StreamNative.take(handle, nowMs)?.let(::run)
}

/**
 * Carries the connections of a session's declared streams (LLP 1016.000 D12). The engine decides when
 * each one opens and ends. Every function runs on the owner thread.
 */
internal class EventStreams(
    val owner: Executor,
    val later: (Runnable, Long) -> Boolean,
    val forget: (Runnable) -> Unit,
    val address: (String) -> String,
    /** Gives the engine one input of a connection and runs the commands that it answers with. */
    val input: (id: Long, kind: Int, status: Int, data: ByteArray) -> Unit,
) {
    private val open = HashMap<Long, EventStream>()

    fun run(commands: ByteArray) {
        val data = ByteBuffer.wrap(commands).order(ByteOrder.LITTLE_ENDIAN)
        while (data.hasRemaining()) {
            val kind = data.get().toInt()
            val id = data.long
            when (kind) {
                0 -> {
                    val idle = data.int
                    val wait = data.int
                    val request = String(ByteArray(data.int).also(data::get)).split('\u0000')
                    val stream = EventStream(this, id, request, idle, wait)
                    open[id] = stream
                    stream.check()
                }
                1 -> open[id]?.read()
                else -> open.remove(id)?.cancel()
            }
        }
    }

    fun holds(stream: EventStream) = open[stream.id] === stream

    /** Call when the app returns: the clock of the timers stands still while the device sleeps. */
    fun wake() = open.values.toList().forEach(EventStream::check)

    fun close() {
        open.values.forEach(EventStream::cancel)
        open.clear()
    }
}

/** One connection. A thread of its own waits for the server, one read at a time. */
internal class EventStream(
    private val host: EventStreams,
    val id: Long,
    private val request: List<String>,
    private val idle: Int,
    wait: Int,
) {
    private val timer = Runnable { host.owner.execute(::check) }

    /** When the connection opens, and then when its silence has lasted too long. */
    private var due = SystemClock.elapsedRealtime() + wait
    private var started = false

    /** The engine has taken the last read. */
    private val taken = Semaphore(0)

    @Volatile private var cancelled = false

    @Volatile private var connection: HttpURLConnection? = null

    fun check() {
        if (!host.holds(this)) return
        host.forget(timer)
        if (due <= SystemClock.elapsedRealtime()) {
            if (started) return host.input(id, IDLE, 0, ByteArray(0))
            started = true
            hear()
            thread(isDaemon = true, name = "ExactStream", block = ::follow)
        }
        host.later(timer, due - SystemClock.elapsedRealtime())
    }

    fun read() {
        hear()
        taken.release()
    }

    fun cancel() {
        cancelled = true
        host.forget(timer)
        connection?.disconnect()
        taken.release()
    }

    private fun hear() {
        due = SystemClock.elapsedRealtime() + idle
    }

    private fun send(kind: Int, status: Int = 0, data: ByteArray = ByteArray(0)) = host.owner.execute {
        if (!host.holds(this)) return@execute
        // The system closes the sockets of a sleeping app, which can be why no byte came.
        val silent = kind >= CLOSED && due <= SystemClock.elapsedRealtime()
        if (kind == OPEN) hear()
        host.input(id, if (silent) IDLE else kind, status, data)
    }

    private fun follow() {
        try {
            val connection = URL(host.address(request[0])).openConnection() as? HttpURLConnection
                ?: throw IOException("The address is not an HTTP URL")
            this.connection = connection
            connection.instanceFollowRedirects = false
            connection.useCaches = false
            // They also end a thread whose connection was cancelled before it had a socket.
            connection.connectTimeout = idle
            connection.readTimeout = idle
            // The platform would ask for gzip, and a server that compresses holds events back.
            connection.setRequestProperty("Accept-Encoding", "identity")
            for (at in 1 until request.size - 1 step 2) connection.addRequestProperty(request[at], request[at + 1])
            if (cancelled) return
            val status = connection.responseCode
            send(OPEN, status, connection.contentType.orEmpty().toByteArray())
            // The engine ends every other answer.
            if (status != 200) return
            val piece = ByteArray(PIECE)
            while (!cancelled) {
                val count = connection.inputStream.read(piece)
                if (count < 0) return send(CLOSED)
                send(BYTES, data = piece.copyOf(count))
                taken.acquire()
            }
        } catch (_: SocketTimeoutException) {
            send(IDLE)
        } catch (error: Exception) {
            send(FAILED, data = (error.message ?: "$error").toByteArray())
        } finally {
            connection?.disconnect()
        }
    }

    /** The kinds of `StreamInput` in its order. */
    private companion object {
        const val OPEN = 0
        const val BYTES = 1
        const val CLOSED = 2
        const val IDLE = 3
        const val FAILED = 4

        /** A burst reaches the engine in small parts, so that a touch can run between them. */
        const val PIECE = 1024
    }
}
