package android.net

import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

class ConnectivityManager(val isActiveNetworkMetered: Boolean)

object TrafficStats {
    var bytes = 100_000L
    private val readers = LinkedBlockingQueue<Thread>()

    fun reader(): Thread {
        val worker = checkNotNull(readers.poll(5, TimeUnit.SECONDS)) { "No byte count during preparation" }
        check(worker !== Thread.currentThread()) { "Read the byte count on the main thread" }
        return worker
    }

    fun getUidRxBytes(uid: Int): Long {
        check(uid == android.os.Process.myUid())
        readers.add(Thread.currentThread())
        return bytes
    }
}
