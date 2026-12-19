package exact.android.images

import exact.android.SceneState

// NativeEvent ordinals checked against the scene table by the hybrid session test.
internal const val IMAGE_LOAD = 21
internal const val IMAGE_ERROR = 38

/** Loads and errors share one publication fence. A handler can replace the next target. */
internal class ImageResults(
    private val scene: SceneState,
    private val post: (Long, Int, Int, Int, (Boolean) -> Unit) -> Unit,
) {
    fun flush(errors: ImageErrors) {
        errors.dispatch { spec, settle ->
            val event = if (errors.sendingLoad) IMAGE_LOAD else IMAGE_ERROR
            post(scene.revision, spec.node, spec.generation, event, settle)
        }
    }
}

internal fun ImageStore.flushTargets() {
    results?.flush(errors)
}
