package exact.android

import android.app.AlertDialog
import android.content.DialogInterface
import android.graphics.drawable.GradientDrawable
import android.os.IBinder
import android.os.Looper
import android.view.MotionEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import exact.android.images.ImageStore
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicInteger
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.shadow.api.Shadow
import org.robolectric.shadows.ShadowInputMethodManager
import org.robolectric.shadows.ShadowViewRootImpl
import org.robolectric.util.ReflectionHelpers

/** Android closes the keyboard only for a window that is still there. */
@Implements(InputMethodManager::class)
class WindowKeyboard : ShadowInputMethodManager() {
    @Implementation override fun hideSoftInputFromWindow(token: IBinder?, flags: Int): Boolean =
        token != null && super.hideSoftInputFromWindow(token, flags)
}

/** The fields of a dialog mount with the page. Their `autofocus` counts when the dialog opens. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 36], manifest = Config.NONE, qualifiers = "mdpi")
class DialogAutofocusTest {
    private val activity = Robolectric.buildActivity(ExactActivity::class.java).get()
    private var keyboard = false
    private val scene = SceneState()
    private val images = ImageStore(activity, activity.assets, HttpTransport({ error("No HTTP") }, false), { it }) {}
    private val measurer = TextMeasurer(1f)
    private val vectors = ExactVectorRenderer(activity.assets)
    private val theme = ExactThemeState()
    private val page = ExactCanvasView(
        activity, scene, measurer, images, vectors, theme,
        { _, _, _ -> }, { _, _ -> }, { _, _, _, _, _ -> }, {},
    )
    /** How often the host asked the app to close a dialog. */
    private val closes = AtomicInteger()
    private val typed = mutableListOf<String>()
    private val owner = OwnerGate("DialogAutofocusTest")
    private val dialogs = ExactDialogHost(
        activity, scene, measurer, images, vectors, theme, owner,
        handleProvider = { closes.incrementAndGet(); 0L }, nowMsProvider = { 0L }, onDrainOwner = {}, onPress = { _, _, _ -> },
        onScrollReport = { _, _, _ -> }, onGestureCommit = { _, _, _, _, _, _ -> },
        onCreateSheetFieldHost = { root, canvas, active ->
            ExactFieldHost(
                activity, activity.packageName, root, scene, canvas, isSurfaceActive = active,
                onDispatchText = { id, _, gen, text, _, settled ->
                    typed += text
                    scene.nodes.getValue(id).text = text.uppercase()
                    settled(gen, true, false)
                },
                onDispatchEnd = { _, _, _, _, _, _ -> },
                onDispatchFocus = { _, _, _, _ -> },
            )
        },
        onSheetLocalScroll = {}, hostCanvas = { page },
    )

    private fun node(id: Int, parent: Int, what: Int, dialog: Boolean = false, autofocus: Boolean = false) {
        scene.nodes[id] = SceneNode(id).apply {
            parentId = parent
            kind = what
            generation = 1
            if (dialog) flags = FLAG_DIALOG_ROOT
            if (autofocus) scrollFlags = 16
            y = (id % 10) * 40f
            width = 200f
            height = if (dialog) 200f else 40f
        }
        if (what == KIND_FIELD) scene.editableIds.add(id)
    }

    init {
        node(10, 0, KIND_BOX, dialog = true)
        node(11, 10, KIND_FIELD)
        node(12, 10, KIND_FIELD, autofocus = true)
        node(13, 10, KIND_FIELD, autofocus = true)
        scene.nodes.getValue(10).children = intArrayOf(11, 12, 13)
        dialogs.onActivityActiveChanged(true)
        shadowOf(activity.getSystemService(InputMethodManager::class.java))
            .setSoftInputVisibilityHandler { keyboard = it }
    }

    private fun show(kind: Int, open: Int, dark: Boolean = false, closedby: Int = 2, action: String? = null) {
        val tail = ByteBuffer.allocate(128).order(ByteOrder.LITTLE_ENDIAN)
        tail.putInt(ExactDialogHost.DIALOG_TAIL_MAGIC).putInt(1).putInt(10).putInt(1)
        tail.put(kind.toByte()).put(1).put(closedby.toByte()).put(open.toByte()).put(GRABBER_AUTO.toByte()).putInt(0)
        repeat(3) { tail.putInt(0) }
        tail.putInt(if (action == null) 0 else 1)
        if (action != null) tail.putInt(14).putInt(1).put(0).put(1).putInt(action.length).put(action.toByteArray()).putInt(0)
        if (open != 0) tail.putInt(1).putInt(10) else tail.putInt(0)
        tail.flip()
        dialogs.applyTail(tail)
        dialogs.sync(dark, commands = null)
        shadowOf(Looper.getMainLooper()).idle()
        val window = dialogs.topWindow()?.decorView ?: return
        val root = ReflectionHelpers.callInstanceMethod<Any>(View::class.java, window, "getViewRootImpl")
        Shadow.extract<ShadowViewRootImpl>(root).callWindowFocusChanged(true)
        shadowOf(Looper.getMainLooper()).idle()
    }

    private fun focused() = dialogs.topFields()?.focusedField()?.nodeId

    @After fun close() {
        show(1, open = 0)
        images.shutdown()
    }

    @Test fun aSheetStartsInItsFirstAutofocusFieldEachTime() = opens(1)

    @Test fun aPopoverDoesToo() = opens(1, open = 2)

    @Test fun anAlertDoesToo() = opens(0)

    private fun opens(kind: Int, open: Int = 1) {
        repeat(2) {
            keyboard = false
            show(kind, open)
            assertEquals(12, focused())
            assertTrue("no keyboard", keyboard)
            // An update of the open dialog leaves the focus where the person put it.
            dialogs.topFields()!!.bindings.getValue(11).view.requestFocus()
            show(kind, open)
            assertEquals(11, focused())
            show(kind, open = 0)
        }
    }

    @Test @Config(shadows = [WindowKeyboard::class]) fun theKeyboardClosesWithTheDialog() {
        for (kind in 0..1) {
            show(kind, open = 1)
            assertTrue("no keyboard", keyboard)
            show(kind, open = 0)
            assertFalse("the keyboard stays", keyboard)
        }
        show(0, open = 1, action = "Send")
        // A button takes the focus off the field before the app closes the alert.
        (dialogs.presented.getValue(10).dialog as AlertDialog).getButton(DialogInterface.BUTTON_POSITIVE).performClick()
        show(0, open = 0)
        assertFalse("the keyboard stays", keyboard)
        // The theme builds an open alert again, which keeps its keyboard.
        show(0, open = 1)
        show(0, open = 1, dark = true)
        assertTrue("no keyboard", keyboard)
    }

    @Test fun anAlertThatTheThemeBuildsAgainKeepsItsFocus() {
        show(0, open = 1)
        val first = dialogs.topFields()!!
        first.bindings.getValue(13).view.requestFocus()
        show(0, open = 1, dark = true)
        assertNotSame(first, dialogs.topFields())
        assertEquals(13, focused())
    }

    /** The next scene can open another sheet, whose field then takes the focus. */
    @Test fun aThemeChangeRepaintsASheetAndLeavesItsFieldsToTheNextScene() {
        show(1, open = 1)
        val request = arrayListOf(13)
        scene.autofocusRequests = request
        dialogs.onThemeChanged(true, syncingDialogs = false)
        val sheet = dialogs.presented.getValue(10)
        assertTrue(sheet.sheetCanvas!!.isDarkMode)
        assertEquals(theme.sheetSurfaceArgb(true), (sheet.sheetCard!!.background as GradientDrawable).color!!.defaultColor)
        assertSame(request, scene.autofocusRequests)
        show(1, open = 1, dark = true)
        assertNull(scene.autofocusRequests)
    }

    /** Its buttons are Android's own, so no canvas hears the press. */
    @Test fun aButtonOfAnAlertEndsTheCompositionFirst() {
        val node = scene.nodes.getValue(12)
        node.flags = FLAG_EDITABLE or FLAG_FIELD_POLICY or FLAG_FIELD_INPUT or FLAG_FIELD_COMPUTED
        show(0, open = 1, action = "Send")
        val edit = dialogs.topFields()!!.bindings.getValue(12).view
        val keyboard = edit.onCreateInputConnection(EditorInfo())!!
        keyboard.setComposingText("yes", 1)
        show(0, open = 1, action = "Send")
        assertEquals("yes", edit.text.toString())
        val before = closes.get()
        val alert = dialogs.presented.getValue(10).dialog as AlertDialog
        alert.getButton(DialogInterface.BUTTON_POSITIVE).performClick()
        assertEquals("YES", edit.text.toString())
        assertEquals(listOf("yes"), typed)
        CountDownLatch(1).run { owner.post(::countDown); await() }
        assertEquals(1, closes.get() - before)
    }

    @Test fun accessibilityServicesReachTheFieldOfAnAlertWhileItIsInFront() {
        show(0, open = 1)
        val field = dialogs.topFields()!!.bindings.getValue(12).view
        assertTrue(field.createAccessibilityNodeInfo().isEditable)
        dialogs.onActivityActiveChanged(false)
        assertFalse(field.createAccessibilityNodeInfo().isEditable)
        dialogs.onActivityActiveChanged(true)
        assertTrue(field.createAccessibilityNodeInfo().isEditable)
    }

    /** TalkBack passes a text by if a layout around it says that it takes a press. */
    @Test fun aPressBesideASheetClosesItAndNoLayoutAroundItIsAButton() {
        for (closedby in listOf(2, 1)) {
            show(1, open = 1, closedby = closedby)
            val field = dialogs.topFields()!!.bindings.getValue(12).view
            val around = generateSequence(field.parent) { it.parent }.filterIsInstance<View>().toList()
            for (layout in around) layout.createAccessibilityNodeInfo().let {
                assertFalse("$layout", it.isClickable || it.isFocusable)
            }
            val before = closes.get()
            for (action in listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP)) {
                val touch = MotionEvent.obtain(0, 0, action, 1f, 1f, 0)
                around.last().dispatchTouchEvent(touch)
                touch.recycle()
            }
            CountDownLatch(1).run { owner.post(::countDown); await() }
            assertEquals(if (closedby == 2) 1 else 0, closes.get() - before)
            show(1, open = 0)
        }
    }

    @Test fun aFieldThatTakesNoTextIsPassedBy() {
        for (what in listOf(FLAG_DISABLED, FLAG_FIELD_READONLY)) {
            scene.nodes.getValue(12).flags = what
            show(1, open = 1)
            assertEquals(13, focused())
            show(1, open = 0)
        }
    }
}
