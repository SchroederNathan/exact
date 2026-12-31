// Kotlin gap program for `packages` (LLP 1279 step 5c).
import exact.app.*

class PackagesApp {
    fun probePackages(): String = "unsupported"
    fun probeRefusal(): String = "unsupported"
}

val exactApp = exactExport(::PackagesApp, "probePackages", "probeRefusal")
