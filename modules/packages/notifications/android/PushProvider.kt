package exact.modules.exact_notifications

import android.app.NotificationManager
import android.content.Context
import android.os.Build
import android.util.Log
import com.google.android.gms.tasks.Task
import com.google.firebase.FirebaseApp
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import exact.android.ExactModuleContext
import exact.android.ExactPermissionDenied
import kotlin.coroutines.suspendCoroutine

/** Where a server reaches this installation. */
internal class PushSubscription(val token: String, val apnsEnvironment: String?, val provider: String?)

/** Registers the app with Firebase Cloud Messaging. Its address is a token, which every version of a server takes. */
@Suppress("DEPRECATION")
internal class PushProvider(private val reminders: ReminderProvider) {
    suspend fun subscribePush(context: ExactModuleContext): PushSubscription {
        val app = checkNotNull(context.androidContext).applicationContext
        val manager = app.getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 33 && !manager.areNotificationsEnabled()) reminders.permit(context, true)
        if (!manager.areNotificationsEnabled()) throw ExactPermissionDenied("Allow notifications for this app in Settings")
        // The person can find the channels in Settings before the first message.
        manager.prepare(app, pushChannels)
        return PushSubscription(messaging(app).token.answer(), null, "fcm")
    }

    suspend fun unsubscribePush(context: ExactModuleContext) {
        messaging(checkNotNull(context.androidContext).applicationContext).deleteToken().answer()
    }

    private fun messaging(app: Context): FirebaseMessaging {
        FirebaseApp.initializeApp(app)
        return FirebaseMessaging.getInstance()
    }

    private suspend fun <T> Task<T>.answer(): T = suspendCoroutine { call ->
        addOnCompleteListener { done ->
            // The app gets no text of an error. This one can name a setting of the project.
            done.exception?.let { Log.w("ExactPush", "Firebase refused the call", it) }
            call.resumeWith(runCatching { done.result })
        }
    }
}

/**
 * Posts a message that arrives while the app is open, and one that carries only data. Its base class posts the
 * others. Android can start it without the app's activity.
 */
class PushService : FirebaseMessagingService() {
    override fun onCreate() {
        // The app starts Firebase at its first use, not with every process.
        FirebaseApp.initializeApp(this)
        super.onCreate()
        // Both kinds of post need a channel that exists, also one that an update of the app added.
        getSystemService(NotificationManager::class.java).prepare(this, pushChannels)
    }

    override fun onMessageReceived(message: RemoteMessage) {
        val data = message.data
        val fields =
            message.notification?.run { listOf(title, body, channelId, tag) }
                ?: listOf("title", "body", "channelId", "tag").map(data::get)
        val (title, body, named, chosen) = fields.map { it?.ifEmpty { null } }
        if (title == null && body == null) return
        val channel = pushChannels.find { it.id == named }?.id ?: CHANNEL
        // Firebase uses the tag of a message in the same way, so both kinds of post replace each other.
        val tag = chosen ?: "exact.push.${message.messageId}"
        val path = data["navigate"]?.takeIf { it.startsWith("/") }
        getSystemService(NotificationManager::class.java)
            .notify(tag, 0, note(this, channel, tag, title ?: label(this), body, path).build())
    }
}
