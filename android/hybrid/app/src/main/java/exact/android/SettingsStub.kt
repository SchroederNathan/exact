package exact.android

/**
 * The package leaves out the class of this file. Call its functions only under `if (ROOT_SETTINGS)`,
 * and do not take a reference to one, because a reference names the class.
 */
internal const val ROOT_SETTINGS = false

@Suppress("UNUSED_PARAMETER")
internal fun createApp(plan: ByteArray, preferences: android.content.SharedPreferences): Long =
    error("Root settings were not selected")

internal inline fun android.content.Context.flushSettings() {}

internal fun ExactActivity.settingsSaved(): java.util.concurrent.CompletableFuture<HttpReply>? = null
