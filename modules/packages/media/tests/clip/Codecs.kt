package android.media

import android.view.Surface
import java.nio.ByteBuffer
import java.util.concurrent.Executor

object AudioFormat {
    const val CHANNEL_IN_MONO = 16
    const val ENCODING_PCM_16BIT = 2
}

class AudioTimestamp {
    companion object { const val TIMEBASE_MONOTONIC = 0 }
    var nanoTime = 0L
    var framePosition = 0L
}

class AudioRecord(source: Int, rate: Int, channels: Int, format: Int, bytes: Int) {
    companion object {
        const val READ_NON_BLOCKING = 1
        const val RECORDSTATE_RECORDING = 3
        const val STATE_INITIALIZED = 1
        const val SUCCESS = 0
        var dry = false
        var minimum = 1
        var available = true
        fun getMinBufferSize(rate: Int, channels: Int, format: Int) = minimum
    }
    val state = if (available && bytes >= minimum) STATE_INITIALIZED else 0
    val recordingState = RECORDSTATE_RECORDING
    fun registerAudioRecordingCallback(executor: Executor, listener: AudioManager.AudioRecordingCallback) = check(state == 1)
    fun startRecording() {}
    private var reads = 0
    fun read(data: ShortArray, offset: Int, size: Int, mode: Int): Int {
        // The first poll at stop finds the microphone between packets.
        if (++reads == 2 || reads == 3 || dry && reads > 1) return 0
        data.fill(42)
        return size
    }
    fun getTimestamp(stamp: AudioTimestamp, base: Int): Int {
        stamp.nanoTime = MediaCodec.origin + MediaCodec.gap
        return SUCCESS
    }
    fun stop() {}
    fun release() {}
}

object MediaCodecInfo {
    object CodecCapabilities { const val COLOR_FormatSurface = 1 }
    object CodecProfileLevel { const val AACObjectLC = 2 }
}

class MediaCodec(private val video: Boolean) {
    companion object {
        const val CONFIGURE_FLAG_ENCODE = 1
        const val BUFFER_FLAG_CODEC_CONFIG = 2
        const val BUFFER_FLAG_END_OF_STREAM = 4
        const val INFO_OUTPUT_FORMAT_CHANGED = -2
        var origin = 0L
        var shift = 0L
        var gap = 0L
        var slow = false
        var earlyAudio = false
        var videoReady = false
        var capacity = 2048
        val pcm = mutableListOf<Short>()
        fun createEncoderByType(type: String) = MediaCodec(type == MediaFormat.MIMETYPE_VIDEO_AVC)
    }
    class BufferInfo {
        var offset = 0
        var size = 0
        var presentationTimeUs = 0L
        var flags = 0
        fun set(start: Int, bytes: Int, time: Long, bits: Int) {
            offset = start
            size = bytes
            presentationTimeUs = time
            flags = bits
        }
    }
    lateinit var outputFormat: MediaFormat
    private val buffer = ByteBuffer.allocateDirect(capacity)
    private val outputs = ArrayDeque<BufferInfo>()
    private var formatPending = true
    private val index = if (video) 7 else 9
    fun configure(format: MediaFormat, surface: Surface?, crypto: Any?, flags: Int) { outputFormat = format }
    fun createInputSurface() = Surface()
    fun start() {
        if (video) {
            videoReady = false
            origin = exact.modules.exact_media.System.nanoTime()
            for (us in listOf(0, 35_000)) outputs.add(BufferInfo().apply { set(0, 1, origin / 1000 + shift + us, 0) })
        } else if (earlyAudio) {
            outputs.add(BufferInfo().apply { set(0, 1, 0, 0) })
        }
    }
    fun dequeueInputBuffer(timeout: Long) = 0
    fun getInputBuffer(index: Int) = buffer
    fun queueInputBuffer(index: Int, offset: Int, bytes: Int, time: Long, flags: Int) {
        if (slow) android.os.SystemClock.delayMs += 6_000
        repeat(bytes / 2) { pcm.add(buffer.getShort(it * 2)) }
        outputs.add(BufferInfo().apply { set(offset, bytes, time, flags) })
    }
    fun dequeueOutputBuffer(info: BufferInfo, timeout: Long): Int {
        if (earlyAudio && video && !videoReady) {
            videoReady = true
            return -1
        }
        if (!video) check("video/avc" in MediaMuxer.tracks)
        if (outputs.isEmpty()) return -1
        if (formatPending) {
            formatPending = false
            return INFO_OUTPUT_FORMAT_CHANGED
        }
        outputs.removeFirst().run { info.set(offset, size, presentationTimeUs, flags) }
        return index
    }
    fun getOutputBuffer(id: Int) = buffer.also { check(id == index) }
    fun releaseOutputBuffer(id: Int, render: Boolean) = check(id == index)
    fun signalEndOfInputStream() { outputs.add(BufferInfo().apply { flags = BUFFER_FLAG_END_OF_STREAM }) }
    fun release() {}
}

class MediaMuxer(private val path: String, kind: Int) {
    object OutputFormat { const val MUXER_OUTPUT_MPEG_4 = 0 }
    companion object {
        val tracks = mutableMapOf<String, MutableList<Long>>()
    }
    init {
        tracks.clear()
        MediaCodec.pcm.clear()
    }
    fun setOrientationHint(rotation: Int) {}
    fun addTrack(format: MediaFormat): Int {
        check(tracks.put(checkNotNull(format.getString(MediaFormat.KEY_MIME)), mutableListOf()) == null)
        return tracks.size - 1
    }
    fun start() = check(tracks.keys == setOf("video/avc", "audio/mp4a-latm"))
    fun writeSampleData(track: Int, data: ByteBuffer, info: MediaCodec.BufferInfo) {
        val times = tracks.values.elementAt(track)
        check(times.isEmpty() || times.last() <= info.presentationTimeUs) { "Backwards timestamp $times -> ${info.presentationTimeUs}" }
        times.add(info.presentationTimeUs)
    }
    fun stop() {
        MediaMetadataRetriever.files[path] = MediaRecorder()
        java.io.File(path).writeBytes(byteArrayOf(1))
    }
    fun release() {}
}
