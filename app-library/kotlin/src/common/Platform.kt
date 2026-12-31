// Host platform kind shared across Kotlin JVM/Android and Kotlin/Wasm (LLP 1279 step 5c).
package exact.app

enum class PlatformKind(val wire: Int) {
    HOSTLESS(Abi.PLATFORM_HOSTLESS),
    IOS(Abi.PLATFORM_IOS),
    MACOS(Abi.PLATFORM_MACOS),
    ANDROID(Abi.PLATFORM_ANDROID),
    WINDOWS(Abi.PLATFORM_WINDOWS),
    LINUX(Abi.PLATFORM_LINUX),
    WEB(Abi.PLATFORM_WEB),
    WATCHOS(Abi.PLATFORM_WATCHOS);

    companion object {
        fun fromWire(code: Int): PlatformKind = when (code) {
            Abi.PLATFORM_IOS -> IOS
            Abi.PLATFORM_MACOS -> MACOS
            Abi.PLATFORM_ANDROID -> ANDROID
            Abi.PLATFORM_WINDOWS -> WINDOWS
            Abi.PLATFORM_LINUX -> LINUX
            Abi.PLATFORM_WEB -> WEB
            Abi.PLATFORM_WATCHOS -> WATCHOS
            else -> HOSTLESS
        }
    }
}
