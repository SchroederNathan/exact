package exact.android

import android.content.res.ColorStateList
import android.graphics.Color
import android.media.MediaPlayer
import android.text.format.DateUtils
import android.view.Gravity
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.SeekBar
import android.widget.TextView
import kotlin.math.roundToInt

internal const val VIDEO_CONTROLS_ENABLED = true

// Only an override needs extra state. A later authored pause transition takes precedence.
private class UserPosition(spec: ExactVideoHost.VideoSpec, generation: Int, ms: Int, completed: Boolean, paused: Boolean) :
    ExactVideoHost.SavedPlaybackPosition(generation, spec.src, spec.bundled, ms, completed) {
    var paused: Boolean? = paused
}

internal fun ExactVideoHost.VideoSpec.positionWithUserChoice(
    generation: Int, ms: Int, completed: Boolean, paused: Boolean,
): ExactVideoHost.SavedPlaybackPosition = UserPosition(this, generation, ms, completed, paused)

// A stored override initially differs from the authored bit. Once they match,
// the author has taken control again, even if the video is still offscreen.
internal fun ExactVideoHost.SavedPlaybackPosition.observePause(authored: Boolean) {
    if (this is UserPosition && paused == authored) paused = null
}

internal fun ExactVideoHost.SavedPlaybackPosition.userChoice(): Boolean? = (this as? UserPosition)?.paused

// The host owns each TextureView exclusively. The picture keeps its own optional widget
// so a controls-free host needs neither a separate table nor a field on every binding.
private val View.controls get() = tag as? PlaybackControls

internal fun ExactVideoHost.hasControls(nodeId: Int) =
    nodeId != 0 && currentBinding(nodeId)?.view?.controls?.live() == true

private fun ExactCanvasView.controlsChanged() =
    (accessibilityNodeProvider as CanvasAccessibility).onVisibilityGeometryChanged()

internal fun removeControls(canvas: ExactCanvasView, picture: View) {
    val controls = picture.controls ?: return
    picture.tag = null
    controls.retire()
    canvas.controlsChanged()
}

private fun ExactVideoHost.VideoBinding.active(scene: SceneState, canvas: ExactCanvasView, player: MediaPlayer): Boolean {
    if (this.player !== player || !prepared || appliedLifecyclePaused || spec.flags and (1 shl 5) == 0 ||
        scene.videoHost?.currentBinding(nodeId) !== this || !canvas.isAnnouncementSurfaceActive()
    ) return false
    val node = scene.nodes[nodeId] ?: return false
    return !node.isDisabled && !node.isPointerNone && isCanvasTargetLive(scene, nodeId, generation)
}

internal fun syncControls(scene: SceneState, canvas: ExactCanvasView, binding: ExactVideoHost.VideoBinding) {
    val picture = binding.view
    val player = binding.player
    if (player == null || !binding.active(scene, canvas, player)) {
        removeControls(canvas, picture)
        return
    }
    val controls = picture.controls ?: PlaybackControls(
        picture, player,
        isCurrent = { binding.active(scene, canvas, player) },
        toggle = {
            val play = binding.appliedPaused || binding.completed
            binding.appliedPaused = !play
            scene.videoHost?.applyPlayState(binding, explicitResume = play)
            syncControls(scene, canvas, binding)
        },
        seek = { ms ->
            try {
                player.seekTo(ms)
                if (binding.completed) binding.appliedPaused = true
                binding.completed = false
            } catch (_: IllegalStateException) {
                // An asynchronous decoder error can precede its main-thread callback.
            }
        },
    ).also {
        val root = picture.parent as FrameLayout
        picture.tag = it
        root.addView(it, root.indexOfChild(picture) + 1, picture.layoutParams)
        canvas.controlsChanged()
    }
    val node = scene.nodes.getValue(binding.nodeId)
    controls.present(picture, binding.appliedPaused || binding.completed, node, scene.isEffectivelyAxHidden(node.id))
}

/** The controls share the picture's punch hole. Later canvas content stays above both. */
private class PlaybackControls(
    picture: View,
    private val player: MediaPlayer,
    private val isCurrent: () -> Boolean,
    private val toggle: () -> Unit,
    private val seek: (Int) -> Unit,
) : FrameLayout(picture.context) {
    private val access = context.getSystemService(AccessibilityManager::class.java)
    private val exploration = AccessibilityManager.TouchExplorationStateChangeListener { show() }
    private val density = resources.displayMetrics.density
    private val buttonSize = (48f * density).roundToInt()
    private val bar = LinearLayout(context)
    private val play = ImageButton(context)
    private val timeline = SeekBar(context)
    private val clock = TextView(context)
    private var paused: Boolean? = null
    private var retired = false
    private var tracking = false
    private var touching = false
    private var cancelled = false
    private var shownSecond = -1
    private var testId = ""
    private val hide = Runnable {
        if (canHide()) {
            bar.visibility = INVISIBLE
            removeCallbacks(tick)
        }
    }
    private val tick = Runnable { refresh() }

    init {
        player.setOnSeekCompleteListener { refresh() }
        isFocusable = true
        isClickable = true
        setOnClickListener {
            if (bar.visibility == VISIBLE && canHide()) hide.run() else show()
        }
        bar.gravity = Gravity.CENTER_VERTICAL
        bar.setBackgroundColor(0xB8000000.toInt())
        play.setBackgroundColor(Color.TRANSPARENT)
        play.setColorFilter(Color.WHITE)
        play.setOnClickListener { if (live()) toggle() }
        bar.addView(play, LinearLayout.LayoutParams(buttonSize, buttonSize))
        timeline.contentDescription = "Seek"
        timeline.thumbTintList = ColorStateList.valueOf(Color.WHITE)
        timeline.progressTintList = ColorStateList.valueOf(Color.WHITE)
        timeline.progressBackgroundTintList = ColorStateList.valueOf(0x66ffffff)
        timeline.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onStartTrackingTouch(view: SeekBar) {
                tracking = true
                removeCallbacks(tick)
                removeCallbacks(hide)
            }

            override fun onProgressChanged(view: SeekBar, position: Int, fromUser: Boolean) {
                if (!fromUser || !live()) return
                display(position)
                // TalkBack and keyboard adjustments have no start/stop tracking callbacks.
                if (!tracking) commit(position)
            }

            override fun onStopTrackingTouch(view: SeekBar) {
                tracking = false
                if (cancelled) refresh() else commit(view.progress)
            }
        })
        bar.addView(timeline, LinearLayout.LayoutParams(0, buttonSize, 1f))
        clock.setTextColor(Color.WHITE)
        clock.textSize = 12f
        clock.setSingleLine()
        clock.setPaddingRelative(0, 0, (12f * density).roundToInt(), 0)
        bar.addView(clock)
        addView(bar, LayoutParams(LayoutParams.MATCH_PARENT, buttonSize, Gravity.BOTTOM))
    }

    fun live(): Boolean = !retired && isCurrent()

    private fun canHide() = paused == false && !touching && !tracking &&
        !bar.hasFocus() && access?.isTouchExplorationEnabled != true

    private fun scheduleHide() {
        removeCallbacks(hide)
        if (isAttachedToWindow && isShown && windowVisibility == VISIBLE && canHide()) postDelayed(hide, 5_000)
    }

    private fun show() {
        if (!live()) return
        bar.visibility = VISIBLE
        refresh()
        scheduleHide()
    }

    private fun commit(position: Int) {
        if (!live() || !timeline.isEnabled) return
        seek(position.coerceIn(0, timeline.max))
        scheduleHide()
    }

    private fun display(position: Int) {
        val seconds = position.coerceAtLeast(0) / 1000
        if (seconds == shownSecond) return
        shownSecond = seconds
        val duration = if (timeline.isEnabled) DateUtils.formatElapsedTime(timeline.max / 1000L) else "--:--"
        val elapsed = DateUtils.formatElapsedTime(seconds.toLong())
        clock.text = "$elapsed / $duration"
        if (android.os.Build.VERSION.SDK_INT >= 30) timeline.stateDescription = clock.text
    }

    private fun refresh() {
        removeCallbacks(tick)
        if (!isAttachedToWindow || !isShown || windowVisibility != VISIBLE ||
            bar.visibility != VISIBLE || tracking || !live()
        ) return
        try {
            val duration = player.duration.coerceAtLeast(0)
            if (timeline.max != duration || timeline.isEnabled != (duration > 0)) {
                timeline.max = duration
                timeline.isEnabled = duration > 0
                shownSecond = -1
            }
            val position = player.currentPosition.coerceAtLeast(0)
            timeline.progress = position
            display(position)
        } catch (_: IllegalStateException) {
            return
        }
        if (paused == false) postDelayed(tick, 250)
    }

    override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(info)
        if (testId.isNotEmpty()) info.viewIdResourceName = "${context.packageName}:id/$testId"
    }

    fun present(picture: View, paused: Boolean, node: SceneNode, hideAccessibility: Boolean) {
        if (layoutParams !== picture.layoutParams) layoutParams = picture.layoutParams
        z = picture.z + 0.25f
        if (clipBounds != picture.clipBounds) clipBounds = picture.clipBounds
        if (outlineProvider !== picture.outlineProvider) outlineProvider = picture.outlineProvider
        clipToOutline = picture.clipToOutline
        alpha = picture.alpha
        scaleX = picture.scaleX
        scaleY = picture.scaleY
        rotation = picture.rotation
        testId = if (hideAccessibility) "" else node.testId
        contentDescription = if (hideAccessibility) null else node.label.ifEmpty { null }
        importantForAccessibility = when {
            hideAccessibility -> IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            testId.isNotEmpty() || node.label.isNotEmpty() -> IMPORTANT_FOR_ACCESSIBILITY_YES
            else -> IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        if (this.paused == paused) return
        this.paused = paused
        keepScreenOn = !paused
        play.contentDescription = if (paused) "Play" else "Pause"
        play.setImageResource(if (paused) android.R.drawable.ic_media_play else android.R.drawable.ic_media_pause)
        show()
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        clock.visibility = if (w >= buttonSize * 5) VISIBLE else GONE
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        val action = event.actionMasked
        if (action == MotionEvent.ACTION_DOWN) {
            if (!live() || clipBounds?.contains(event.x.toInt(), event.y.toInt()) == false) return false
            touching = true
            removeCallbacks(hide)
        }
        cancelled = action == MotionEvent.ACTION_CANCEL
        if (action == MotionEvent.ACTION_UP || cancelled) touching = false
        val handled = super.dispatchTouchEvent(event)
        if (!touching && !retired) scheduleHide()
        return handled
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (live() && event.action == KeyEvent.ACTION_DOWN) {
            if (event.keyCode == KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE || event.keyCode == KeyEvent.KEYCODE_SPACE) {
                if (event.repeatCount == 0) toggle()
                return true
            }
            if (bar.visibility != VISIBLE) {
                show()
                play.requestFocus()
                return true
            }
        }
        return super.dispatchKeyEvent(event)
    }

    override fun onWindowVisibilityChanged(visibility: Int) {
        super.onWindowVisibilityChanged(visibility)
        if (visibility == VISIBLE) show() else stopClock()
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        access?.addTouchExplorationStateChangeListener(exploration)
        show()
    }

    private fun stopClock() {
        removeCallbacks(hide)
        removeCallbacks(tick)
    }

    override fun onDetachedFromWindow() {
        stopClock()
        access?.removeTouchExplorationStateChangeListener(exploration)
        super.onDetachedFromWindow()
    }

    fun retire() {
        retired = true
        keepScreenOn = false
        player.setOnSeekCompleteListener(null)
        stopClock()
        timeline.setOnSeekBarChangeListener(null)
        play.setOnClickListener(null)
        (parent as? ViewGroup)?.removeView(this)
    }
}
