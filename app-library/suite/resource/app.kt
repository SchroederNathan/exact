import exact.app.*

class ResourceApp {
    fun greet(key: String): String {
        if (key == "bad") throw ExactError.code("E_REFUSED", "bad key")
        return "hello:$key"
    }
}

val exactApp = exactExport(::ResourceApp, "greet")
