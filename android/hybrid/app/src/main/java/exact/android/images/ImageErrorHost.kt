package exact.android.images

import exact.android.IMAGE_ERROR
import exact.android.Native
import exact.android.OwnerGate
import exact.android.SceneState

internal fun ImageStore.dispatchImageErrors(
    scene: SceneState,
    owner: OwnerGate,
    handle: () -> Long,
    nowMs: () -> Long,
    settle: (() -> Unit) -> Unit,
) {
    val session = handle()
    if (session == 0L) return
    dispatchErrors { target, done ->
        val revision = scene.revision
        owner.post {
            val h = handle()
            if (h != session) return@post
            // A newer scene may already be on its way to the UI. Recheck the mount after it settles.
            val deferred = Native.hasPendingRevision(h) || !errors.canPost(target)
            val accepted = !deferred &&
                Native.nativeEvent(h, revision, target.node, target.generation, IMAGE_ERROR, "", nowMs())
            // Due work inside nativeEvent can invalidate an otherwise current image. Even
            // if that work publishes no delta, recheck this demand once it has settled.
            val refused = !accepted && !deferred && !Native.hasPendingRevision(h)
            settle {
                if (refused) errors.refused(revision)
                done(!accepted)
            }
        }
    }
}
