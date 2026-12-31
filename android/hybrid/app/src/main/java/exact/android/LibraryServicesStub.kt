@file:Suppress("NOTHING_TO_INLINE", "UNUSED_PARAMETER")
package exact.android

import android.app.Activity
import android.content.Intent

internal const val LIBRARY_SERVICES = false

internal inline fun installLibraryServices(handle: Long, activity: Activity): Any? = null

internal inline fun libraryServicesLife(host: Any?, kind: Int) {}

internal inline fun libraryServicesTrimMemory(host: Any?, level: Int) {}

internal inline fun libraryServicesActivityResult(
    host: Any?,
    requestCode: Int,
    resultCode: Int,
    data: Intent?,
): Boolean = false

internal inline fun closeLibraryServices(host: Any?) {}
