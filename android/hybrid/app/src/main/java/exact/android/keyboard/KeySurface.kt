package exact.android

import android.content.Context
import android.graphics.Rect
import android.text.InputType
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import java.text.BreakIterator

internal const val KEY_SURFACES = true
internal const val KEY = 6

private const val TAKES_KEYS = (1 shl 14) or FLAG_FOCUSABLE
/** On a canvas: `inputmode="text"`. */
private const val OPENS_KEYBOARD = 1 shl 8
/** A keyboard may ask to delete more than any line holds. */
private const val MOST_DELETED = 256

internal object KeyNative {
    /** Runs the actions of a key. Returns whether one of them called `preventDefault()`. */
    @JvmStatic external fun send(handle: Long, revision: Long, node: Int, generation: Int, key: String, nowMs: Long): Boolean
}

/** A canvas or box with `tabindex` and `keydown`. */
internal val SceneNode.takesKeys: Boolean
    get() = flags and (TAKES_KEYS or FLAG_DISABLED) == TAKES_KEYS &&
        (kind == KIND_BOX || kind == KIND_PRESSABLE || kind == KIND_SCROLL)

internal open class KeyHit : CanvasHitState() {
    /** The innermost element under the touch that takes keys, unless a control inside it has the touch. */
    var keysId = 0
}

internal fun CanvasHitResult.meetKeys(node: SceneNode) {
    if (keysId == 0 && pressableId == 0 && fieldId == 0 && nativeViewId == 0 && videoTap == null && node.takesKeys) {
        keysId = node.id
    }
}

/** The view that has Android's focus for whichever element of the scene takes the keys. */
abstract class KeyCanvas(context: Context) : ControlCanvas(context) {
    internal val keys = KeyFocus(this)

    override fun dispatchKeyEvent(event: KeyEvent) = keys.hears(event) || super.dispatchKeyEvent(event)

    override fun onCheckIsTextEditor() = keys.typing

    override fun onCreateInputConnection(attributes: EditorInfo): InputConnection? = keys.connect(attributes)

    override fun onFocusChanged(gained: Boolean, direction: Int, from: Rect?) {
        super.onFocusChanged(gained, direction, from)
        if (!gained) keys.lost()
    }

    override fun onWindowFocusChanged(focused: Boolean) {
        super.onWindowFocusChanged(focused)
        if (focused) keys.windowReady()
    }
}

/** Gives [id] the keys. Returns false for an element that is hidden, disabled, inert or covered. */
internal fun ExactCanvasView.focusKeys(id: Int): Boolean = keys.focus(id)

/** `focus("id")` and `blur()`. An [id] of 0 takes the keys from any element. */
internal fun ExactCanvasView.commandKeys(id: Int, blur: Boolean) {
    if (!blur) keys.focus(id) else if (keys.has(id)) keys.release()
}

/** The element that takes the keys, or that took them until the canvas [left] the focus. */
internal fun ExactCanvasView.keysNode(left: Boolean): Int? = if (left) keys.left else keys.id

internal fun ExactCanvasView.syncKeys() = keys.sync()

/** Tab waits for the app's answer and moves the focus only if the app let it. */
internal fun ExactActivity.dispatchKeyOnOwner(canvas: ExactCanvasView, rev: Long, node: Int, gen: Int, key: String) {
    checkInputFrame()
    owner.execute {
        val h = sessionHandle
        if (h == 0L) return@execute
        val taken = KeyNative.send(h, rev, node, gen, key, nowMs())
        val step = if (key.startsWith("Tab\n")) View.FOCUS_FORWARD else if (key.startsWith("Shift+Tab\n")) View.FOCUS_BACKWARD else 0
        if (step != 0 && !taken) postOwnerResult { canvas.keys.moveOn(node, step) }
        drainOwner()
    }
}

/** Which element of one canvas takes the keys, and its connection to the software keyboard (LLP 1172.015 §2.2). */
internal class KeyFocus(private val view: KeyCanvas) {
    private val canvas get() = view as ExactCanvasView
    private val scene get() = canvas.scene
    private val input get() = view.context.getSystemService(InputMethodManager::class.java)
    var id = 0
        private set
    /** The element that had the keys when another view took the focus. */
    var left = 0
        private set
    private var generation = 0
    private var awaitsWindow = false
    /** The accent of a dead key, for the next character. */
    private var accent = 0

    /** Whether the element asks for the software keyboard. */
    var typing = false
        private set

    fun has(id: Int) = this.id != 0 && (id == 0 || id == this.id)

    private fun target(id: Int) = scene.nodes[id]?.takeIf {
        it.takesKeys && it.width > 0f && it.height > 0f &&
            isCanvasTargetLive(scene, id, it.generation, canvas.renderRootOverride)
    }

    private fun current() = if (id != 0) target(id)?.takeIf { it.generation == generation } else null

    fun focus(id: Int): Boolean {
        val node = target(id) ?: return false
        this.id = id
        generation = node.generation
        accent = 0
        typing = node.flags and OPENS_KEYBOARD != 0
        if (!view.isFocused && !view.requestFocus()) {
            forget()
            return false
        }
        showKeyboard()
        return true
    }

    fun release() {
        forget()
        showKeyboard()
    }

    /** Another view took the focus. */
    fun lost() {
        if (typing) view.post {
            if (!typing && view.rootView.findFocus()?.onCheckIsTextEditor() != true) hide()
        }
        left = id
        forget()
    }

    private fun forget() {
        id = 0
        typing = false
        awaitsWindow = false
    }

    /** The scene changed. */
    fun sync() {
        if (id == 0) return
        val node = current() ?: return release()
        val types = node.flags and OPENS_KEYBOARD != 0
        if (types == typing) return
        typing = types
        showKeyboard()
    }

    private fun showKeyboard() {
        input?.restartInput(view)
        if (!typing) return hide()
        // Android connects the keyboard after the focus change.
        view.post {
            awaitsWindow = typing && !view.hasWindowFocus()
            if (typing && !awaitsWindow) input?.showSoftInput(view, 0)
        }
    }

    private fun hide() {
        input?.hideSoftInputFromWindow(view.windowToken, 0)
    }

    fun windowReady() {
        if (awaitsWindow) showKeyboard()
    }

    fun moveOn(from: Int, direction: Int) {
        if (current()?.id != from) return
        view.focusSearch(direction)?.takeIf { it !== view }?.requestFocus(direction)
    }

    fun connect(attributes: EditorInfo): InputConnection? {
        if (!typing) return null
        attributes.inputType = InputType.TYPE_NULL
        attributes.imeOptions = EditorInfo.IME_ACTION_NONE or EditorInfo.IME_FLAG_NO_FULLSCREEN or
            EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
        return Keyboard()
    }

    /** Returns whether the key goes no further. */
    fun hears(event: KeyEvent, soft: Boolean = false): Boolean {
        val node = current() ?: return false
        if (event.isSystem || event.keyCode == KeyEvent.KEYCODE_BACK) return false
        if (event.action == KeyEvent.ACTION_DOWN) {
            val key = keyOf(event) ?: return false
            send(node, event.modifiers() + key, if (soft) "" else codeOf(event.keyCode), event.repeatCount > 0)
        }
        // Chords with Meta are Android's too.
        return !event.isMetaPressed
    }

    private fun send(node: SceneNode, key: String, code: String = "", repeats: Boolean = false) =
        canvas.commitGesture(node.id, KEY, "$key\n$code\n$repeats\nfalse")

    private fun type(key: String) {
        send(current() ?: return, key)
    }

    private fun typeAll(text: CharSequence) {
        val whole = text.toString()
        val characters = BreakIterator.getCharacterInstance().apply { setText(whole) }
        var from = characters.first()
        var to = characters.next()
        while (to != BreakIterator.DONE) {
            when (val character = whole.substring(from, to)) {
                "\n", "\r", "\r\n" -> type("Enter")
                "\t" -> type("Tab")
                else -> type(character)
            }
            from = to
            to = characters.next()
        }
    }

    /**
     * Each edit of the software keyboard is a key. The connection holds no text, so a delete arrives
     * with nothing before the caret. `TYPE_NULL` asks for no suggestions or corrections.
     */
    private inner class Keyboard : BaseInputConnection(view, false) {
        private var composed: CharSequence = ""

        override fun commitText(text: CharSequence, position: Int): Boolean {
            composed = ""
            typeAll(text)
            return true
        }

        override fun setComposingText(text: CharSequence, position: Int): Boolean {
            composed = text.toString()
            return true
        }

        override fun finishComposingText(): Boolean = commitText(composed, 1)

        override fun deleteSurroundingText(before: Int, after: Int): Boolean {
            repeat(before.coerceAtMost(MOST_DELETED)) { type("Backspace") }
            repeat(after.coerceAtMost(MOST_DELETED)) { type("Delete") }
            return true
        }

        override fun deleteSurroundingTextInCodePoints(before: Int, after: Int) = deleteSurroundingText(before, after)

        override fun performEditorAction(action: Int): Boolean {
            type("Enter")
            return true
        }

        // A key sent through the window would arrive after text that the keyboard commits later.
        override fun sendKeyEvent(event: KeyEvent) = hears(event, soft = true) || super.sendKeyEvent(event)
    }

    /** The key's name in a `KeyboardEvent`, or null for a key that Android can turn into another one. */
    private fun keyOf(event: KeyEvent): String? = when (event.keyCode) {
        KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER, KeyEvent.KEYCODE_DPAD_CENTER -> "Enter"
        KeyEvent.KEYCODE_SPACE -> " "
        KeyEvent.KEYCODE_SHIFT_LEFT, KeyEvent.KEYCODE_SHIFT_RIGHT -> "Shift"
        KeyEvent.KEYCODE_CTRL_LEFT, KeyEvent.KEYCODE_CTRL_RIGHT -> "Control"
        KeyEvent.KEYCODE_ALT_LEFT, KeyEvent.KEYCODE_ALT_RIGHT -> "Alt"
        KeyEvent.KEYCODE_META_LEFT, KeyEvent.KEYCODE_META_RIGHT -> "Meta"
        else -> named(event.keyCode) ?: characterOf(event)
    }

    private fun characterOf(event: KeyEvent): String? {
        val chord = event.isCtrlPressed || event.isMetaPressed
        var character = if (chord) 0 else event.unicodeChar
        // With Alt, many layouts have no character. The key then has its own.
        if (character == 0) {
            character = event.getUnicodeChar(
                event.metaState and (KeyEvent.META_SHIFT_MASK or KeyEvent.META_CAPS_LOCK_ON or KeyEvent.META_NUM_LOCK_ON),
            )
        }
        if (character == 0) return null
        if (character and KeyCharacterMap.COMBINING_ACCENT != 0) {
            accent = character and KeyCharacterMap.COMBINING_ACCENT_MASK
            return "Dead"
        }
        val joined = if (accent == 0) 0 else KeyEvent.getDeadChar(accent, character)
        accent = 0
        return String(Character.toChars(if (joined != 0) joined else character))
    }
}

private fun KeyEvent.modifiers() = buildString {
    if (isShiftPressed) append("Shift+")
    if (isCtrlPressed) append("Control+")
    if (isAltPressed) append("Alt+")
    if (isMetaPressed) append("Meta+")
}

/** The key's place on the keyboard, as [UI Events](https://www.w3.org/TR/uievents-code/) names it. */
private fun codeOf(key: Int): String = named(key) ?: when (key) {
    in KeyEvent.KEYCODE_A..KeyEvent.KEYCODE_Z -> "Key${'A' + (key - KeyEvent.KEYCODE_A)}"
    in KeyEvent.KEYCODE_0..KeyEvent.KEYCODE_9 -> "Digit${key - KeyEvent.KEYCODE_0}"
    in KeyEvent.KEYCODE_NUMPAD_0..KeyEvent.KEYCODE_NUMPAD_9 -> "Numpad${key - KeyEvent.KEYCODE_NUMPAD_0}"
    KeyEvent.KEYCODE_ENTER -> "Enter"
    KeyEvent.KEYCODE_SPACE -> "Space"
    KeyEvent.KEYCODE_MINUS -> "Minus"
    KeyEvent.KEYCODE_EQUALS -> "Equal"
    KeyEvent.KEYCODE_LEFT_BRACKET -> "BracketLeft"
    KeyEvent.KEYCODE_RIGHT_BRACKET -> "BracketRight"
    KeyEvent.KEYCODE_BACKSLASH -> "Backslash"
    KeyEvent.KEYCODE_SEMICOLON -> "Semicolon"
    KeyEvent.KEYCODE_APOSTROPHE -> "Quote"
    KeyEvent.KEYCODE_GRAVE -> "Backquote"
    KeyEvent.KEYCODE_COMMA -> "Comma"
    KeyEvent.KEYCODE_PERIOD -> "Period"
    KeyEvent.KEYCODE_SLASH -> "Slash"
    KeyEvent.KEYCODE_NUMPAD_ENTER -> "NumpadEnter"
    KeyEvent.KEYCODE_NUMPAD_ADD -> "NumpadAdd"
    KeyEvent.KEYCODE_NUMPAD_SUBTRACT -> "NumpadSubtract"
    KeyEvent.KEYCODE_NUMPAD_MULTIPLY -> "NumpadMultiply"
    KeyEvent.KEYCODE_NUMPAD_DIVIDE -> "NumpadDivide"
    KeyEvent.KEYCODE_NUMPAD_DOT -> "NumpadDecimal"
    KeyEvent.KEYCODE_SHIFT_LEFT -> "ShiftLeft"
    KeyEvent.KEYCODE_SHIFT_RIGHT -> "ShiftRight"
    KeyEvent.KEYCODE_CTRL_LEFT -> "ControlLeft"
    KeyEvent.KEYCODE_CTRL_RIGHT -> "ControlRight"
    KeyEvent.KEYCODE_ALT_LEFT -> "AltLeft"
    KeyEvent.KEYCODE_ALT_RIGHT -> "AltRight"
    KeyEvent.KEYCODE_META_LEFT -> "MetaLeft"
    KeyEvent.KEYCODE_META_RIGHT -> "MetaRight"
    else -> ""
}
