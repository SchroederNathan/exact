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
    dispatchErrors { target, done ->
        val revision = scene.revision
        owner.post {
            val h = handle()
            if (h == 0L) return@post
            // A newer scene may already be on its way to the UI. Recheck the mount after it settles.
            val retry = Native.hasPendingRevision(h)
            if (!retry) {
                Native.nativeEvent(h, revision, target.node, target.generation, IMAGE_ERROR, "", nowMs())
            }
            settle { done(retry) }
        }
    }
}
