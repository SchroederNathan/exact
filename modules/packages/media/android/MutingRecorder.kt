package exact.modules.exact_media

import android.annotation.SuppressLint
import android.app.Activity
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioRecord
import android.media.AudioTimestamp
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.media.MediaMuxer
import android.media.MediaRecorder
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Size
import android.view.Surface
import exact.android.ExactCallFailure
import exact.android.ExactModuleContext
import java.io.File
import java.nio.ByteBuffer
import java.util.concurrent.Executor
import kotlin.coroutines.suspendCoroutine

private const val RATE = 48_000
private const val SECOND = 1_000_000L

internal suspend fun VideoProvider.setVideoRecordingMuted(context: ExactModuleContext, muted: Boolean) {
    fun inactive(): Nothing = throw ExactCallFailure("NotRecording", VideoProvider.NOT_RECORDING)
    // Start runs on the main queue. A worker can reach mute before that queue runs Start.
    val take = current ?: suspendCoroutine<Take?> { reply ->
        Handler(Looper.getMainLooper()).post { reply.resumeWith(Result.success(current)) }
    } ?: inactive()
    onThread {
        if (take.ended) inactive()
        val recorder = take.activeRecorder
        if (recorder == null) take.startMuted = muted else recorder.mute(muted)
    }
}

/** Both encoders run on the camera handler. Only the first picture waits for the AAC format. */
internal class MovieRecorder(
    activity: Activity, private val thread: Handler, private val end: () -> Unit, private val fail: (Exception) -> Unit,
) {
    private lateinit var microphone: AudioRecord
    private lateinit var muxer: MediaMuxer
    private lateinit var video: MediaCodec
    private lateinit var audio: MediaCodec
    lateinit var surface: Surface
        private set
    private var pictures = -1
    private var sound = -1
    private var writing = false
    private var firstUs = -1L
    private var originUs = 0L
    private var latestUs = -1L
    private var limitUs = 0L
    private var frames = 0L
    private var read = 0L
    private val gate = MovieSound()
    private var pending = 0
    private var cursor = 0
    private var packetStart: Long? = null
    private var atFrame = 0L
    private val stamp = AudioTimestamp()
    private val pcm = ShortArray(1024)
    private val info = MediaCodec.BufferInfo()
    private val timeout = Runnable { end() }

    @SuppressLint("MissingPermission")
    fun prepare(
        size: Size, rate: Int, bits: Int, rotation: Int, limit: Int, file: File,
        answers: Executor, listener: AudioManager.AudioRecordingCallback,
    ) {
        limitUs = limit * 1000L
        muxer = MediaMuxer(file.path, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
        muxer.setOrientationHint(rotation)
        video = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
        val picture = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, size.width, size.height)
        picture.setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
        picture.setInteger(MediaFormat.KEY_FRAME_RATE, rate)
        picture.setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 1)
        picture.setInteger(MediaFormat.KEY_BIT_RATE, bits)
        video.configure(picture, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        surface = video.createInputSurface()
        audio = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_AAC)
        val format = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_AAC, RATE, 1)
        format.setInteger(MediaFormat.KEY_AAC_PROFILE, MediaCodecInfo.CodecProfileLevel.AACObjectLC)
        format.setInteger(MediaFormat.KEY_BIT_RATE, 128_000)
        audio.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        val channels = AudioFormat.CHANNEL_IN_MONO
        val encoding = AudioFormat.ENCODING_PCM_16BIT
        val minimum = AudioRecord.getMinBufferSize(RATE, channels, encoding)
        if (minimum <= 0) unavailable()
        microphone = AudioRecord(
            MediaRecorder.AudioSource.CAMCORDER, RATE, channels, encoding, maxOf(minimum, RATE * 2 * 3),
        )
        if (microphone.state != AudioRecord.STATE_INITIALIZED) unavailable()
        microphone.registerAudioRecordingCallback(answers, listener)
    }

    private fun unavailable(): Nothing =
        throw ExactCallFailure("Unavailable", "Cannot record from this microphone at 48 kHz.")

    fun start(muted: Boolean, pictures: () -> Unit) {
        if (muted) gate.setMuted(true, Long.MIN_VALUE)
        video.start()
        audio.start()
        microphone.startRecording()
        if (microphone.recordingState != AudioRecord.RECORDSTATE_RECORDING) unavailable()
        pictures()
        thread.post(pump)
        thread.postDelayed(timeout, limitUs / 1000)
    }

    fun mute(muted: Boolean) = gate.setMuted(muted, System.nanoTime())

    private val pump = object : Runnable {
        override fun run() {
            try {
                drain(video)
                if (firstUs >= 0) {
                    for (packet in 0 until 16) if (!feed()) break
                    drain(audio)
                }
                thread.postDelayed(this, 10)
            } catch (error: Exception) {
                fail(error)
            }
        }
    }

    private var input = -1
    private fun feed(finishing: Boolean = false): Boolean {
        val remaining = limitUs * RATE / SECOND - frames
        if (remaining <= 0) return false
        if (input < 0) input = audio.dequeueInputBuffer(0)
        if (input < 0) return false
        if (pending == 0) {
            pending = microphone.read(pcm, 0, pcm.size, AudioRecord.READ_NON_BLOCKING)
            check(pending >= 0) { "Unavailable: microphone read failed ($pending)" }
            if (pending == 0) return false
            val timed = microphone.getTimestamp(stamp, AudioTimestamp.TIMEBASE_MONOTONIC) == AudioRecord.SUCCESS
            val startNs = stamp.nanoTime + (read - stamp.framePosition) * 1_000_000_000L / RATE
            read += pending
            // Map the first sample to the picture clock. Small clock jitter must not splice the signal.
            val offset = (startNs / 1000 - originUs) * RATE / SECOND
            atFrame = if (timed && kotlin.math.abs(offset - frames) > RATE / 100) offset else frames
            packetStart = if (timed) startNs else null
            cursor = -1
        }
        if (cursor < 0) {
            val now = if (finishing) Long.MAX_VALUE else System.nanoTime()
            if (!gate.silence(pcm, pending, packetStart, now)) return false
            cursor = 0
        }
        val buffer = checkNotNull(audio.getInputBuffer(input))
        buffer.clear()
        val samples = buffer.order(java.nio.ByteOrder.nativeOrder()).asShortBuffer()
        val room = minOf(remaining, samples.remaining().toLong()).toInt()
        check(room > 0) { "Unavailable: AAC input cannot hold a sample" }
        val count: Int
        if (atFrame > frames) {
            count = minOf(atFrame - frames, room.toLong()).toInt()
            repeat(count) { samples.put(0) }
        } else {
            val skip = minOf(frames - atFrame, pending.toLong()).toInt()
            count = minOf(pending - skip, room)
            samples.put(pcm, cursor + skip, count)
            cursor += skip + count
            pending -= skip + count
            atFrame += skip + count
            if (count == 0) return true
        }
        audio.queueInputBuffer(input, 0, count * 2, frames * SECOND / RATE, 0)
        frames += count
        input = -1
        return true
    }

    private var held = -1
    private val first = MediaCodec.BufferInfo()

    private fun drain(codec: MediaCodec, finishing: Boolean = false) {
        var deadline = if (finishing) SystemClock.uptimeMillis() + 10_000 else 0L
        val picture = codec === video
        while (true) {
            if (picture && held >= 0 && !writing) return
            if (finishing) check(SystemClock.uptimeMillis() < deadline) { "Unavailable: encoder did not finish" }
            val index = codec.dequeueOutputBuffer(info, if (finishing) 10_000 else 0)
            if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                val track = muxer.addTrack(codec.outputFormat)
                if (picture) pictures = track else sound = track
                if (pictures >= 0 && sound >= 0) {
                    muxer.start()
                    writing = true
                    if (held >= 0) {
                        write(video, held, first)
                        held = -1
                    }
                }
            } else if (index >= 0) {
                if (info.size > 0 && info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0) {
                    if (picture && firstUs < 0) {
                        firstUs = info.presentationTimeUs
                        // Encoder surfaces normally use monotonic time. A sensor timestamp
                        // ahead of that clock may include time spent asleep.
                        val now = System.nanoTime() / 1000
                        originUs = if (firstUs <= now) firstUs
                        else firstUs - (SystemClock.elapsedRealtimeNanos() / 1000 - now)
                    }
                    if (picture) info.presentationTimeUs -= firstUs
                    if (!writing) {
                        check(picture && pictures >= 0)
                        held = index
                        first.set(info.offset, info.size, info.presentationTimeUs, info.flags)
                        return
                    }
                    write(codec, index, info)
                } else codec.releaseOutputBuffer(index, false)
                if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) return
            } else if (!finishing) return
            if (finishing && index >= 0) deadline = SystemClock.uptimeMillis() + 10_000
        }
    }

    private fun write(codec: MediaCodec, index: Int, sample: MediaCodec.BufferInfo) {
        if (sample.presentationTimeUs in 0 until limitUs) {
            val track = if (codec === video) pictures else sound
            muxer.writeSampleData(track, checkNotNull(codec.getOutputBuffer(index)), sample)
            latestUs = maxOf(latestUs, sample.presentationTimeUs)
        }
        codec.releaseOutputBuffer(index, false)
    }

    fun stop() {
        val stopUs = System.nanoTime() / 1000
        drain(video)
        check(firstUs >= 0) { "Unavailable: no picture" }
        limitUs = minOf(limitUs, maxOf(1_000L, stopUs - originUs, latestUs + 1))
        // A slow encoder may still be consuming a long queue. Time out only a stall.
        var deadline = SystemClock.uptimeMillis() + 10_000
        var emptySince: Long? = null
        var padding = false
        while (true) {
            check(SystemClock.uptimeMillis() < deadline) { "Unavailable: audio encoder did not finish" }
            drain(audio)
            if (input < 0) input = audio.dequeueInputBuffer(10_000)
            if (input < 0) continue
            if (frames >= limitUs * RATE / SECOND) break
            if (padding && pending == 0) {
                pending = pcm.size
                cursor = 0
                atFrame = frames
            }
            if (feed(finishing = true)) {
                deadline = SystemClock.uptimeMillis() + 10_000
                emptySince = null
            } else {
                val now = SystemClock.uptimeMillis()
                if (now - (emptySince ?: now) >= 100) {
                    // Keep buffered pictures through stop even if the microphone ended first.
                    check(frames > 0) { "Unavailable: no sound" }
                    pcm.fill(0)
                    padding = true
                    continue
                }
                if (emptySince == null) emptySince = now
                Thread.sleep(2)
            }
        }
        microphone.stop()
        val duration = maxOf(latestUs + 1, frames * SECOND / RATE)
        limitUs = duration
        audio.queueInputBuffer(input, 0, 0, duration, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
        drain(audio, finishing = true)
        check(writing) { "Unavailable: no sound" }
        video.signalEndOfInputStream()
        drain(video, finishing = true)
        // A zero-size end sample gives the last picture and AAC packet the same end time.
        info.set(0, 0, duration, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
        val empty = ByteBuffer.allocateDirect(0)
        for (track in listOf(pictures, sound)) muxer.writeSampleData(track, empty, info)
        muxer.stop()
    }

    fun release() {
        thread.removeCallbacks(pump)
        thread.removeCallbacks(timeout)
        if (::microphone.isInitialized) microphone.release()
        if (::surface.isInitialized) surface.release()
        if (::video.isInitialized) video.release()
        if (::audio.isInitialized) audio.release()
        // A failed encoder can leave an incomplete track that the muxer refuses to finalize.
        if (::muxer.isInitialized) runCatching { muxer.release() }
    }
}

/** A queued packet can cross either edge of a mute, including after the user has restored sound. */
internal class MovieSound {
    private val changes = java.util.ArrayDeque<Long>()
    private var silent = false
    private var requested = false
    private var latest = Long.MIN_VALUE

    fun setMuted(muted: Boolean, now: Long) {
        if (requested == muted) return
        requested = muted
        changes.addLast(now)
    }

    // Keep the last four AAC frames editable. Encoder priming and overlapping
    // windows can carry earlier sound into the first 80 ms of a mute.
    fun silence(samples: ShortArray, count: Int, start: Long?, now: Long = Long.MAX_VALUE): Boolean {
        if (start == null || start <= latest) {
            if (silent || changes.isNotEmpty() || latest != Long.MIN_VALUE) samples.fill(0)
            return true
        }
        val through = start + ((count + 4 * 1024) * 1_000_000_000L + RATE - 1) / RATE
        if (now < through) return false
        latest = start
        while (changes.isNotEmpty() && changes.first <= start) {
            silent = !silent
            changes.removeFirst()
        }
        if (silent || changes.isNotEmpty() && changes.first < through) samples.fill(0)
        return true
    }
}
