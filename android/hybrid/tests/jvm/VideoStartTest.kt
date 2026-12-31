package exact.android

import android.media.MediaPlayer
import android.net.ConnectivityManager
import android.net.TrafficStats
import android.os.Handler
import com.sun.net.httpserver.HttpServer
import java.net.HttpURLConnection
import java.net.InetSocketAddress
import java.net.URI
import java.net.URL
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread

object VideoStartTest {
    @JvmStatic fun main(args: Array<String>) {
        val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        val root = URI("http://127.0.0.1:${server.address.port}/feed/")
        val sizes = listOf(180, 540, 360, 1080)
        val master = "#EXTM3U\n" + sizes.joinToString("") {
            val path = if (it == 540) root.toString().replace("http:", "HTTP:") else ""
            "#EXT-X-STREAM-INF:BANDWIDTH=${it * 5000},RESOLUTION=${it * 16 / 9}x$it\n$path$it.m3u8?clip=1\n"
        }
        val origin = URI("https://cdn.example.com/master.m3u8")
        val player = StartPlayer()
        fun ordered(host: String) = player.orderMaster(
            origin, master.replace("HTTP://${root.authority}", "https://$host"), 960, 540, 2,
        )
        check(ordered("CDN.EXAMPLE.COM:443") != null)
        check(ordered("cdn.example.com:444") == null)
        check(ordered("other.example.com") == null)
        check(ordered("user@cdn.example.com") == null)

        val requests = AtomicInteger()
        server.createContext("/feed/") { exchange ->
            requests.incrementAndGet()
            val body = master.toByteArray()
            exchange.sendResponseHeaders(200, body.size.toLong())
            exchange.responseBody.use { it.write(body) }
        }
        val fetching = CountDownLatch(1)
        val finish = CountDownLatch(1)
        server.createContext("/slow") { exchange ->
            fetching.countDown()
            finish.await(5, TimeUnit.SECONDS)
            exchange.close()
        }
        server.start()
        try {
            val uri = root.resolve("master.m3u8")
            check(player.firstVariant(uri, 960, 540, 2) { true } == null)
            check(requests.get() == 0)
            check(player.firstVariant(uri, 960, 540, 2) { requests.get() > 0 } == null)
            val small = checkNotNull(player.firstVariant(uri, 200, 200, 2) { false })
            check("180.m3u8" in small && "1080.m3u8" !in small)
            check(!player.changedBox(320, 180, 2))
            check(player.changedBox(1920, 1080, 2))
            val full = checkNotNull(player.firstVariant(uri, 1920, 1080, 2) { false })
            check(full.lines()[2] == "${root}1080.m3u8?clip=1")
            check(player.changedBox(200, 200, 2))

            val bindings = VideoBindings<Unit>(4)
            val previous = startPlayer(bindings) as StartPlayer
            previous.rates.record(250_000, 1_000_000_000)
            previous.release()
            val next = startPlayer(bindings) as StartPlayer
            val low = checkNotNull(next.firstVariant(uri, 1920, 1080, 2) { false })
            check(low.lines()[2] == "${root}180.m3u8?clip=1" && "1080.m3u8" in low)
            val quoted = master.replace("BANDWIDTH=5400000", """X-NOTE="a,AVERAGE-BANDWIDTH=1,b",BANDWIDTH=5400000""")
            check(next.orderMaster(uri, quoted, 1920, 1080, 2)?.lines()?.get(2) == "${root}180.m3u8?clip=1")
            val average = master.replace("BANDWIDTH=1800000", "AVERAGE-BANDWIDTH=1700000,BANDWIDTH=1800000")
            check(next.orderMaster(uri, average, 1920, 1080, 2)?.lines()?.get(2) == "${root}360.m3u8?clip=1")
            next.rates.record(1_000_000, 1_000_000_000)
            check(next.firstVariant(uri, 1920, 1080, 2) { false } == full)
            repeat(4) { next.rates.record(250_000, 1_000_000_000) }
            check(next.rates.budget() == 1_700_000.0)
            check(next.rates.budget(System.nanoTime() + 30_000_000_000L) == null)
            check((startPlayer(VideoBindings<Unit>(4)) as StartPlayer).rates.budget() == null)
            val slowest = StartPlayer()
            slowest.rates.record(32_768, 1_000_000_000)
            val cheaper = master.replace("BANDWIDTH=1800000", "BANDWIDTH=300000")
            check(slowest.orderMaster(uri, cheaper, 1920, 1080, 2)?.lines()?.get(2) == "${root}360.m3u8?clip=1")
            resize(uri.toString())
            for ((width, fit, first) in listOf(Triple(960, 2, 540), Triple(640, 2, 360), Triple(320, 3, 540))) {
                val ordered = checkNotNull(player.firstVariant(uri, width, 540, fit) { false })
                lateinit var reader: Thread
                var received = ""
                player.serveMaster(ordered, uri.toString()) { url ->
                    reader = thread {
                        val probe = URL(url).openConnection() as HttpURLConnection
                        probe.requestMethod = "HEAD"
                        check(probe.responseCode == 200 && probe.contentLength == ordered.toByteArray().size)
                        check(probe.inputStream.use { it.read() } == -1)
                        received = URL(url).readText()
                    }
                }
                reader.join(5000)
                val links = received.lines().filter { it.startsWith("http") }
                check(links.first() == "${root}$first.m3u8?clip=1")
                check(links.sorted() == sizes.filter { it <= first }.sorted().map { "${root}$it.m3u8?clip=1" })
            }
            val slow = StartPlayer()
            val fetch = thread {
                try {
                    slow.firstVariant(root.resolve("/slow"), 960, 540, 2) { false }
                } catch (_: java.io.IOException) {
                    // The server has the request but never sends a response.
                }
            }
            check(fetching.await(5, TimeUnit.SECONDS))
            slow.release()
            fetch.join(1000)
            check(!fetch.isAlive) { "released player still fetching a master" }

            val listening = CountDownLatch(1)
            val worker = thread {
                player.serveMaster(master, uri.toString()) { url ->
                    check(url != uri.toString())
                    listening.countDown()
                }
            }
            check(listening.await(5, TimeUnit.SECONDS))
            player.release()
            worker.join(1000)
            check(!worker.isAlive) { "released player still waiting for a master request" }
        } finally {
            finish.countDown()
            server.stop(0)
        }
        println("VideoStartTest passed")
    }

    private fun resize(url: String) {
        val clip = VideoPlaybackTest.Clip {
            context.services[ConnectivityManager::class.java] = ConnectivityManager(false)
            row(VIDEO_BEST or 1, file = url)
        }
        fun prepare(bytes: Long, full: Boolean = false): StartPlayer {
            Handler.runNext()
            val player = MediaPlayer.latest as StartPlayer
            check(player.source != url)
            val master = URL(player.source).readText()
            check("180.m3u8" in master)
            check(("1080.m3u8" in master) == full)
            TrafficStats.reader()
            TrafficStats.bytes += bytes
            player.prepare()
            val worker = TrafficStats.reader()
            worker.join(5000)
            check(!worker.isAlive)
            return player
        }
        val inline = prepare(32_767)
        check(inline.rates.budget() == null)
        inline.position = 1250
        val node = clip.scene.nodes.getValue(1)
        node.width = 200f
        clip.host.sync()
        check(!inline.released)
        node.width = 1920f
        node.height = 1080f
        clip.host.sync()
        check(inline.released)
        val large = prepare(32_768, full = true)
        val budget = checkNotNull(large.rates.budget())
        check("seek 1250 closest" in large.calls && "start" !in large.calls)

        clip.row(VIDEO_BEST, file = url)
        large.complete()
        clip.row(VIDEO_BEST or 1, file = url)
        node.width = 200f
        clip.row(VIDEO_BEST, file = url)
        val replay = prepare(0)
        check(replay.rates.budget() == budget)
        check("start" in replay.calls && replay.position == 0) { "Replay after resize: ${replay.calls}" }
        replay.complete()
        clip.row(VIDEO_BEST or 1, file = url)
        node.width = 1920f
        clip.row(VIDEO_BEST, position = 3f, file = url)
        val moved = prepare(0, full = true)
        check("start" in moved.calls && "seek 3000 closest" in moved.calls)
        clip.host.onDestroy()
    }
}
