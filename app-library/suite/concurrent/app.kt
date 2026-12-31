import exact.app.*

class ConcurrentApp {
    private var bg: String = ""

    fun fastCall(n: Double): String = "fast:${n.toLong()}"

    suspend fun slowCall(kind: String): String {
        if (kind == "bad") throw ExactError.code("E_REFUSED", "bad call")
        val reply = Http.get("https://api.example.test/slow").send()
        return reply.body.decodeToString()
    }

    suspend fun fanOut(count: Double): String {
        val total = count.toInt()
        val bodies = taskScope {
            (0 until total).map { i ->
                val group = if (i < 17) 0 else if (i < 34) 1 else 2
                val url = "https://api.example.test/fan/$group/$i"
                async {
                    Http.get(url).send().body.decodeToString()
                }
            }.awaitAll()
        }
        if (bodies.size < 35) return "${bodies.size}"
        val a = bodies[0]
        val b = bodies[17]
        val c = bodies[34]
        val ok = (0 until 17).all { bodies[it] == a } &&
            (17 until 34).all { bodies[it] == b } &&
            (34 until total).all { bodies[it] == c }
        if (!ok) return "mismatch"
        return "$total:$a:$b:$c"
    }

    suspend fun startBg(): String {
        spawn {
            try {
                val reply = Http.post("https://api.example.test/bg").json("audit").send()
                bg = reply.body.decodeToString()
            } catch (_: ExactError) {
            }
        }
        return "started"
    }

    fun bgState(n: Double): String = if (bg.isEmpty()) "idle" else bg
}

val exactApp = exactExport(::ConcurrentApp, "fastCall", "slowCall", "fanOut", "startBg", "bgState")
