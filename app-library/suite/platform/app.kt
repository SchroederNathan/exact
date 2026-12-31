import exact.app.*

class PlatformApp {
    suspend fun probePlatform(): String {
        val kindName = Platform.mainThread { p ->
            when (p.kind) {
                PlatformKind.HOSTLESS -> "hostless"
                PlatformKind.IOS -> "ios"
                PlatformKind.MACOS -> "macos"
                PlatformKind.ANDROID -> "android"
                PlatformKind.WINDOWS -> "windows"
                PlatformKind.LINUX -> "linux"
                PlatformKind.WEB -> "web"
                PlatformKind.WATCHOS -> "watchos"
            }
        }
        return "platform:$kindName:42"
    }
}

val exactApp = exactExport(::PlatformApp, "probePlatform")
