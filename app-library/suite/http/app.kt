import exact.app.*

class HttpApp {
    suspend fun loadProfile(): String {
        val reply = Http.get("https://api.example.test/profile").send()
        return reply.body.decodeToString()
    }

    suspend fun saveItem(kind: String): String {
        if (kind == "denied") {
            val reply = Http.get("https://denied.example.test/nope").send()
            return reply.body.decodeToString()
        }
        val reply = Http.post("https://api.example.test/items")
            .header("X-Client", "suite")
            .json("tea")
            .send()
        val tag = reply.header("x-tag") ?: ""
        val body = reply.body.decodeToString()
        return "${reply.status}:$tag:$body"
    }
}

val exactApp = exactExport(::HttpApp, "loadProfile", "saveItem")
