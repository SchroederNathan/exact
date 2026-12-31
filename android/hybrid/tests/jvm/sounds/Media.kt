package android.media

import android.os.Handler

class AudioAttributes {
    companion object {
        const val USAGE_MEDIA = 1
        const val USAGE_ASSISTANCE_SONIFICATION = 13
        const val CONTENT_TYPE_SONIFICATION = 4
    }
    class Builder {
        fun setUsage(usage: Int) = this
        fun setContentType(type: Int) = this
        fun build() = AudioAttributes()
    }
}

class AudioFocusRequest(val listener: AudioManager.OnAudioFocusChangeListener) {
    class Builder(gain: Int) {
        private lateinit var listener: AudioManager.OnAudioFocusChangeListener
        fun setAudioAttributes(attributes: AudioAttributes) = this
        fun setOnAudioFocusChangeListener(value: AudioManager.OnAudioFocusChangeListener, handler: Handler) =
            apply { listener = value }
        fun build() = AudioFocusRequest(listener)
    }
}

class AudioManager {
    fun interface OnAudioFocusChangeListener { fun onAudioFocusChange(change: Int) }

    fun requestAudioFocus(request: AudioFocusRequest): Int {
        if (refuses) return 0
        holder = request
        return AUDIOFOCUS_REQUEST_GRANTED
    }

    fun abandonAudioFocusRequest(request: AudioFocusRequest): Int {
        if (holder === request) holder = null
        return AUDIOFOCUS_REQUEST_GRANTED
    }

    companion object {
        const val AUDIOFOCUS_REQUEST_GRANTED = 1
        const val AUDIOFOCUS_GAIN = 1
        const val AUDIOFOCUS_GAIN_TRANSIENT = 2
        const val AUDIOFOCUS_GAIN_TRANSIENT_MAY_DUCK = 3
        const val AUDIOFOCUS_LOSS = -1
        const val AUDIOFOCUS_LOSS_TRANSIENT = -2
        const val AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK = -3

        /** The request that Android keeps informed. */
        var holder: AudioFocusRequest? = null
        var refuses = false
    }
}

class AudioFormat {
    class Builder {
        fun setEncoding(value: Int) = this
        fun setChannelMask(value: Int) = this
        fun build() = AudioFormat()
    }
    companion object {
        const val ENCODING_PCM_16BIT = 2
        const val CHANNEL_OUT_STEREO = 12
    }
}

class AudioTrack(val mode: Int) {
    companion object {
        const val PERFORMANCE_MODE_LOW_LATENCY = 1
        const val PERFORMANCE_MODE_POWER_SAVING = 2
        const val MODE_STATIC = 0
        val live = mutableListOf<Int>()
    }
    class Builder {
        private var mode = 0
        fun setPerformanceMode(value: Int) = apply { mode = value }
        fun setAudioFormat(value: AudioFormat) = this
        fun setAudioAttributes(value: AudioAttributes) = this
        fun setBufferSizeInBytes(value: Int) = this
        fun setTransferMode(value: Int) = this
        fun build() = AudioTrack(mode)
    }
    fun write(data: ByteArray, offset: Int, length: Int) = length
    fun setLoopPoints(start: Int, end: Int, count: Int) = 0
    fun play() { live.add(mode) }
    fun release() { check(live.remove(mode)) }
}
