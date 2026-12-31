package android.speech

import android.app.Activity
import android.content.Context
import android.content.Intent

class SpeechRecognizer(private val local: Boolean) {
    companion object {
        const val RESULTS_RECOGNITION = "results_recognition"
        var available = false
        var offline = false
        val devices = mutableListOf<SpeechRecognizer>()
        fun isRecognitionAvailable(context: Context) = available
        fun isOnDeviceRecognitionAvailable(context: Context) = offline
        fun createSpeechRecognizer(activity: Activity) = SpeechRecognizer(false)
        fun createOnDeviceSpeechRecognizer(activity: Activity) = SpeechRecognizer(true)
    }

    lateinit var listener: RecognitionListener
    var destroyed = false
    var stopping = false

    fun setRecognitionListener(value: RecognitionListener) { listener = value }
    fun startListening(intent: Intent) {
        check(local == (android.os.Build.VERSION.SDK_INT >= 31 && offline))
        check(intent.action == RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
        check(intent.extras[RecognizerIntent.EXTRA_LANGUAGE] == "en-US")
        check(intent.extras[RecognizerIntent.EXTRA_PARTIAL_RESULTS] == true)
        devices.add(this)
    }
    fun stopListening() {
        check(!stopping && !destroyed)
        stopping = true
    }
    fun destroy() {
        check(!destroyed)
        destroyed = true
    }
}
