@file:Suppress("UNUSED_PARAMETER")

package exact.android

import android.content.Context
import android.media.MediaPlayer

internal const val VIDEO_START = false

internal typealias VideoBindings<T> = HashMap<Int, T>

internal fun MediaPlayer.changedBox(width: Int, height: Int, fit: Int) = false
internal fun MediaPlayer.preparedStart() = Unit
internal fun startPlayer(bindings: VideoBindings<*>): MediaPlayer = error("Video start is absent")

internal fun MediaPlayer.startVideo(
    context: Context, source: String, width: Int, height: Int, fit: Int, ready: (String) -> Unit,
) = Unit
