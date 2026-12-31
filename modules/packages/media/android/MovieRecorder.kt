package exact.modules.exact_media

import android.app.Activity
import android.media.AudioManager
import android.media.MediaRecorder
import android.os.Build
import android.os.Handler
import android.util.Size
import java.io.File
import java.util.concurrent.Executor

internal class MovieRecorder(activity: Activity, thread: Handler, val end: () -> Unit, val fail: (Exception) -> Unit) {
    @Suppress("DEPRECATION")
    private val recorder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) MediaRecorder(activity) else MediaRecorder()
    val surface get() = recorder.surface
    fun start(muted: Boolean, pictures: () -> Unit) {
        pictures()
        recorder.start()
    }
    fun stop() = recorder.stop()
    fun release() = recorder.release()

    fun prepare(
        size: Size, rate: Int, bits: Int, rotation: Int, limit: Int, file: File,
        answers: Executor, listener: AudioManager.AudioRecordingCallback,
    ) {
        recorder.setAudioSource(MediaRecorder.AudioSource.CAMCORDER)
        recorder.setVideoSource(MediaRecorder.VideoSource.SURFACE)
        recorder.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
        recorder.setVideoEncoder(MediaRecorder.VideoEncoder.H264)
        recorder.setVideoSize(size.width, size.height)
        recorder.setVideoFrameRate(rate)
        recorder.setVideoEncodingBitRate(bits)
        recorder.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
        recorder.setAudioSamplingRate(48_000)
        recorder.setAudioEncodingBitRate(128_000)
        recorder.setOrientationHint(rotation)
        recorder.setMaxDuration(limit)
        recorder.setOutputFile(file.path)
        recorder.setOnInfoListener { _, what, _ ->
            if (what == MediaRecorder.MEDIA_RECORDER_INFO_MAX_DURATION_REACHED ||
                what == MediaRecorder.MEDIA_RECORDER_INFO_MAX_FILESIZE_REACHED) end()
        }
        recorder.setOnErrorListener { _, what, _ ->
            // `stop` is not allowed after an error, so the file is not a movie.
            fail(IllegalStateException("Unavailable: recorder error $what"))
        }
        recorder.registerAudioRecordingCallback(answers, listener)
        recorder.prepare()
    }
}
