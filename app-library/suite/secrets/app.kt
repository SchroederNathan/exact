// Kotlin gap program for `secrets` (LLP 1279 step 5).
import exact.app.*

class SecretsApp {
    fun secretOp(op: String): String = "unsupported"
}

val exactApp = exactExport(::SecretsApp, "secretOp")
